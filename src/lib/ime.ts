import { useCallback, useEffect, useRef, useState } from "react";

/** Tracks IME composition. The ref version is safe to read inside native
 * listeners without re-binding them; the state version drives rendering. */
export function useComposing() {
  const ref = useRef(false);
  const [composing, setComposing] = useState(false);

  const update = useCallback((value: boolean) => {
    ref.current = value;
    setComposing(value);
  }, []);

  useEffect(() => {
    const onStart = () => update(true);
    const onEnd = () => update(false);
    window.addEventListener("compositionstart", onStart, true);
    window.addEventListener("compositionend", onEnd, true);
    return () => {
      window.removeEventListener("compositionstart", onStart, true);
      window.removeEventListener("compositionend", onEnd, true);
    };
  }, [update]);

  return { composing, composingRef: ref };
}
