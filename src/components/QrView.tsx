import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { errorText } from "../lib/errors";
import { qrSvg } from "../lib/qrSvg";
import type { QrResult } from "../lib/types";

interface Props {
  /** Source text; `build_qr` encodes it. */
  text: string;
  /** A note instead of text: the backend expands {date}/{time}/{clipboard}. */
  noteId?: string;
  /** Copies the source text (not the image) to the clipboard. */
  onCopyText: (text: string) => void;
  /** Short status shown next to the buttons. */
  onStatus?: (text: string, error: boolean) => void;
  /** Reports the text actually encoded (note snippets expanded). */
  onEncoded?: (text: string) => void;
}

/**
 * The QR half of the overlay: code on the left, the encoded text and the
 * actions on the right. Fits the 600x420 window without scrolling; the code
 * itself is 260px across, with the quiet zone inside the white card.
 */
export function QrView({ text, noteId, onCopyText, onStatus, onEncoded }: Props) {
  const [qr, setQr] = useState<QrResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const saveRef = useRef<() => void>(() => {});
  // Callbacks come from the parent as inline arrows, so keep the newest one in
  // a ref: putting them in the load effect's deps would re-request the code
  // every time the overlay status line changes.
  const encodedRef = useRef(onEncoded);
  encodedRef.current = onEncoded;

  useEffect(() => {
    let cancelled = false;
    setQr(null);
    setError(null);
    setCopied(false);
    const load = noteId ? api.buildNoteQr(noteId) : api.buildQr(text);
    load
      .then((result) => {
        if (cancelled) return;
        setQr(result);
        encodedRef.current?.(result.text);
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(errorText(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [noteId, text]);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1800);
    return () => window.clearTimeout(timer);
  }, [copied]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key.toLowerCase() === "s") {
        event.preventDefault();
        event.stopImmediatePropagation();
        saveRef.current();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const encoded = qr?.text ?? text;

  const copyImage = async () => {
    if (busy || !qr) return;
    setBusy(true);
    try {
      await api.copyQrImage(encoded);
      onStatus?.("已复制二维码图片", false);
    } catch (reason) {
      onStatus?.(errorText(reason), true);
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (busy || !qr) return;
    setBusy(true);
    try {
      const path = await api.saveQrPng(encoded);
      if (path) onStatus?.(`已保存到 ${path}`, false);
    } catch (reason) {
      onStatus?.(errorText(reason), true);
    } finally {
      setBusy(false);
    }
  };

  saveRef.current = () => {
    void save();
  };

  const svg = qr ? qrSvg(qr) : null;
  const copyText = async () => {
    if (busy || !qr) return;
    setBusy(true);
    try {
      await api.copyQrText(encoded);
      onCopyText(encoded);
      setCopied(true);
      onStatus?.("已复制原文", false);
    } catch (reason) {
      onStatus?.(errorText(reason), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="qr-view">
      <div className="qr-code" aria-label="二维码">
        {svg ? (
          <svg
            className="qr-svg"
            viewBox={svg.viewBox}
            shapeRendering="crispEdges"
            role="img"
            aria-label="二维码"
          >
            <rect x="0" y="0" width="100%" height="100%" fill="#fff" />
            <path d={svg.path} fill="#000" />
          </svg>
        ) : error ? (
          <p className="qr-error">{error}</p>
        ) : (
          <p className="hint">正在生成二维码…</p>
        )}
      </div>
      <div className="qr-side">
        <div className="qr-text">
          <pre>{encoded}</pre>
        </div>
        {qr && (
          <p className="qr-meta">
            {qr.size}×{qr.size} · 版本 {qr.version} · 纠错 {qr.ecc.toUpperCase()} · {qr.bytes} 字节
          </p>
        )}
        <div className="qr-actions">
          <button
            type="button"
            className="button primary small"
            disabled={!qr || busy}
            onClick={() => void copyImage()}
          >
            复制图片
          </button>
          <button
            type="button"
            className="button ghost small"
            disabled={!qr || busy}
            onClick={() => void save()}
            title="另存为 PNG (Ctrl+S)"
          >
            另存为…
          </button>
          <button
            type="button"
            className="button ghost small"
            disabled={!qr}
            onClick={() => void copyText()}
          >
            {copied ? "已复制 ✓" : "复制原文"}
          </button>
        </div>
      </div>
    </div>
  );
}
