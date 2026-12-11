/**
 * Inline calculator for the search box: arithmetic, percentages, hex/binary
 * input and Unix timestamps. Pure functions, no dependencies.
 *
 * Deliberately small: a shunting-yard parser for + - * / ( ) % with unary
 * minus, numbers in decimal / 0x / 0b, and the result shown in hex/binary
 * next to it when it is a whole number.
 */

export type CalcKind = "number" | "timestamp" | "timestamp13";

/** Anything but digits, hex digits and the e/E of exponents means a word.
 * ([a-z] is not enough: a–f are hex digits, so "0xff" would count as text.) */
const NOT_NUMBER = /[^0-9a-fxbe.\s+\-*/()%]/i;

export interface CalcResult {
  /** What the user typed, for the suggestion line. */
  input: string;
  /** The answer as shown (and copied): localized where that reads better. */
  value: string;
  kind: CalcKind;
  /** The number behind `value`, for the secondary lines. */
  raw?: number;
}

const MAX_INPUT = 120;

/** Operators as the evaluator names them; `* -` are the operators, `neg %` the
 * unary ones. "×÷−" and full-width commas are folded in first. */
function normalize(input: string): string {
  return input
    .replace(/[，,]/g, "")
    .replace(/×/g, "*")
    .replace(/÷/g, "/")
    .replace(/−/g, "-");
}

/** Splits the expression into numbers and operator symbols; null when it
 * holds anything that is not arithmetic. */
function tokenize(text: string): (number | string)[] | null {
  const tokens: (number | string)[] = [];
  let i = 0;
  while (i < text.length) {
    const char = text[i];
    if (char === " ") {
      i += 1;
      continue;
    }
    if ("+-*/()%".includes(char)) {
      tokens.push(char);
      i += 1;
      continue;
    }
    const rest = text.slice(i);
    // A bare 0x/0b with no digits is a zero: 0xff must stay 0xff.
    if (/^0[xb](?![0-9a-f])/i.test(rest)) {
      tokens.push(0);
      i += 1;
      continue;
    }
    const hex = /^0x([0-9a-f]+)/i.exec(rest);
    if (hex) {
      tokens.push(parseInt(hex[1], 16));
      i += hex[0].length;
      continue;
    }
    const bin = /^0b([01]+)/i.exec(rest);
    if (bin) {
      tokens.push(parseInt(bin[1], 2));
      i += bin[0].length;
      continue;
    }
    const decimal = /^\d+(?:\.\d+)?(?:e[+-]?\d+)?/i.exec(rest);
    if (decimal) {
      tokens.push(Number(decimal[0]));
      i += decimal[0].length;
      continue;
    }
    return null;
  }
  return tokens;
}

/** Plain string scan: `%` counts too, so "50%" is a calculation. */
function hasOperator(text: string): boolean {
  for (const char of text) {
    if ("+-*/%()".indexOf(char) >= 0) return true;
  }
  return false;
}
const UNARY = "neg";
const PRECEDENCE = new Map<string, number>([
  ["+", 1],
  ["-", 1],
  ["*", 2],
  ["/", 2],
]);

type Token = number | string;

/**
 * Shunting-yard to an RPN list, then a single left-to-right pass.
 *
 * Rules that matter for a launcher: a leading/after-operator `-` is negation
 * with the highest precedence (`-5 + 8` = 3, `2*-3` = -6); a `%` after a value
 * is the calculator's percent (`50%` = 0.5, `200 * 15%` = 30).
 */
function toRpn(tokens: Token[]): Token[] | null {
  const output: Token[] = [];
  const ops: string[] = [];
  let expectValue = true;

  for (const token of tokens) {
    if (typeof token === "number") {
      if (!expectValue) return null;
      output.push(token);
      expectValue = false;
      continue;
    }
    if (token === "(") {
      if (!expectValue) return null;
      ops.push(token);
      continue;
    }
    if (token === ")") {
      if (expectValue) return null;
      while (ops.length && ops[ops.length - 1] !== "(") {
        output.push(ops.pop()!);
      }
      if (ops.pop() !== "(") return null;
      continue;
    }
    if (token === "%" && !expectValue) {
      output.push("%");
      continue;
    }
    if (token === "-" && expectValue) {
      ops.push(UNARY);
      continue;
    }
    if (token === "+" && expectValue) {
      // Unary plus is a no-op.
      continue;
    }
    const precedence = PRECEDENCE.get(token);
    if (precedence === undefined) return null;
    if (expectValue) return null;
    while (ops.length) {
      const top = ops[ops.length - 1];
      if (top === "(") break;
      // Negation is unary and binds first; other operators pop by precedence.
      if (top === UNARY || PRECEDENCE.get(top)! >= precedence) {
        output.push(ops.pop()!);
      } else {
        break;
      }
    }
    ops.push(token);
    expectValue = true;
  }
  if (expectValue) return null;
  while (ops.length) {
    const op = ops.pop()!;
    if (op === "(") return null;
    output.push(op);
  }
  return output;
}

function runRpn(rpn: Token[]): number | null {
  const stack: number[] = [];
  for (const token of rpn) {
    if (typeof token === "number") {
      stack.push(token);
      continue;
    }
    if (token === "%") {
      const value = stack.pop();
      if (value === undefined) return null;
      stack.push(value / 100);
      continue;
    }
    if (token === UNARY) {
      const value = stack.pop();
      if (value === undefined) return null;
      stack.push(-value);
      continue;
    }
    const b = stack.pop();
    const a = stack.pop();
    if (a === undefined || b === undefined) return null;
    switch (token) {
      case "+":
        stack.push(a + b);
        break;
      case "-":
        stack.push(a - b);
        break;
      case "*":
        stack.push(a * b);
        break;
      case "/":
        if (b === 0) return null;
        stack.push(a / b);
        break;
      default:
        return null;
    }
  }
  if (stack.length !== 1 || !Number.isFinite(stack[0])) return null;
  return stack[0];
}

/** Thousands separators; up to 10 decimals, trailing zeros trimmed. */
export function formatNumber(value: number): string {
  const rounded = Math.round(value * 1e10) / 1e10;
  if (Number.isInteger(rounded)) return rounded.toLocaleString("en-US");
  const fixed = rounded.toFixed(10);
  const [whole, fraction] = fixed.split(".");
  return `${Number(whole).toLocaleString("en-US")}.${fraction.replace(/0+$/, "")}`;
}

/** `YYYY-MM-DD HH:mm:ss` in local time. */
export function formatTimestamp(ms: number): string {
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** Readable span: "3 天 4 小时". */
export function relativeSpan(seconds: number): string {
  const abs = Math.abs(seconds);
  if (abs < 60) return `${Math.round(abs)} 秒`;
  if (abs < 3600) return `${Math.round(abs / 60)} 分钟`;
  if (abs < 86_400) return `${Math.floor(abs / 3600)} 小时 ${Math.round((abs % 3600) / 60)} 分`;
  return `${Math.floor(abs / 86_400)} 天 ${Math.round((abs % 86_400) / 3600)} 小时`;
}

/**
 * Reads the query as a calculation. Returns null unless it clearly is one:
 * an operator or an 0x/0b literal, no letters besides those prefixes, and a
 * finite result. Plain numbers and words stay normal search.
 */
export function calculate(rawInput: string): CalcResult | null {
  const input = rawInput.trim();
  if (!input || input.length > MAX_INPUT) return null;

  // Unix timestamps: 10 digits = seconds, 13 = milliseconds, within 2001–2286.
  if (/^\d{10}$/.test(input) || /^\d{13}$/.test(input)) {
    const isMs = input.length === 13;
    const ms = isMs ? Number(input) : Number(input) * 1000;
    if (ms < 1e12 || ms > 1e13) return null;
    return {
      input,
      value: formatTimestamp(ms),
      kind: isMs ? "timestamp13" : "timestamp",
      raw: isMs ? Math.round(ms / 1000) : Number(input),
    };
  }

  const normalized = normalize(input).replace(/\s+/g, "");
  const isHex = /^0x[0-9a-f]+$/i.test(normalized);
  const isBin = /^0b[01]+$/i.test(normalized);
  // Something has to say "this is a sum": an operator or an 0x/0b literal.
  if (!isHex && !isBin && !hasOperator(normalized)) return null;
  if (NOT_NUMBER.test(normalized)) return null;

  const tokens = tokenize(normalize(input));
  if (!tokens || tokens.length === 0) return null;
  const rpn = toRpn(tokens);
  if (!rpn) return null;
  const value = runRpn(rpn);
  if (value === null) return null;
  return { input, value: formatNumber(value), kind: "number", raw: value };
}

/** Extra lines under the result: hex/binary for whole numbers, "N 前/后" for
 * timestamps. */
export function secondaryLines(result: CalcResult, now = Date.now()): string[] {
  if (result.kind !== "number") {
    const seconds = result.raw ?? 0;
    const diff = Math.round(now / 1000) - seconds;
    return [`${relativeSpan(diff)}${diff >= 0 ? "前" : "后"}`];
  }
  const value = result.raw ?? 0;
  if (!Number.isInteger(value)) return [];
  const abs = Math.abs(value);
  const lines: string[] = [];
  if (value >= 0 && abs < 0x1_0000_0000) lines.push(`0x${value.toString(16).toUpperCase()}`);
  if (value >= 0 && abs < 0x100) lines.push(`0b${value.toString(2)}`);
  if (value > 1e9 && value < 1e10) lines.push(`当作时间戳：${formatTimestamp(value * 1000)}`);
  return lines;
}

if (import.meta.vitest) {
  const { describe, it, expect } = import.meta.vitest;
  const value = (q: string) => calculate(q)?.value ?? null;

  describe("calculate", () => {
    it("does arithmetic with precedence and parentheses", () => {
      expect(value("1+2*3")).toBe("7");
      expect(value("(1+2)*3")).toBe("9");
      expect(value("10 / 4")).toBe("2.5");
      expect(value("2^3")).toBeNull();
      expect(value("1/0")).toBeNull();
      expect(value("2 3")).toBeNull();
    });

    it("accepts ×, full-width punctuation and unary minus", () => {
      expect(value("6 × 7")).toBe("42");
      expect(value("1，000 + 1")).toBe("1,001");
      expect(value("-5 + 8")).toBe("3");
      expect(value("2*-3")).toBe("-6");
      expect(value("--3")).toBe("3");
    });

    it("treats a trailing % as percent", () => {
      expect(value("50%")).toBe("0.5");
      expect(value("200 * 15%")).toBe("30");
    });

    it("converts hex and binary input", () => {
      expect(value("0xff")).toBe("255");
      expect(value("0b1010")).toBe("10");
      expect(value("0xff + 1")).toBe("256");
    });

    it("formats 10 and 13 digit timestamps", () => {
      expect(calculate("1765000000")?.kind).toBe("timestamp");
      expect(calculate("1765000000000")?.kind).toBe("timestamp13");
      expect(value("12345")).toBeNull();
      expect(value("1765000000000000")).toBeNull();
    });

    it("ignores text and plain numbers", () => {
      expect(value("notepad")).toBeNull();
      expect(value("42")).toBeNull();
      expect(value("v1+2")).toBeNull();
    });

    it("suggests hex and binary for whole results", () => {
      expect(calculate("255")).toBeNull();
      expect(secondaryLines({ input: "255", value: "255", kind: "number", raw: 255 })).toEqual([
        "0xFF",
        "0b11111111",
      ]);
    });
  });
}
