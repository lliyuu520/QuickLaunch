import { useEffect, useState } from "react";
import { api } from "./api";

export type Theme = "light" | "dark";

/** Applies the theme to the document. Called before React renders too. */
export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

/**
 * Follows the Windows app theme. WebView2 usually maps it to
 * `prefers-color-scheme`, and the Rust side reads the registry as the
 * authoritative value (WebView2 does not always forward theme changes).
 */
export function useSystemTheme(): Theme {
  const [theme, setTheme] = useState<Theme>(() =>
    document.documentElement.dataset.theme === "light" ? "light" : "dark",
  );

  useEffect(() => {
    let disposed = false;

    const sync = (next: Theme) => {
      if (disposed || next === theme) return;
      applyTheme(next);
      setTheme(next);
    };

    api
      .systemTheme()
      .then(sync)
      .catch(() => undefined);

    const query = window.matchMedia("(prefers-color-scheme: light)");
    const onMedia = () => {
      const next: Theme = query.matches ? "light" : "dark";
      // Confirm with the registry so a stale media query cannot flip the UI.
      api.systemTheme().then(sync).catch(() => sync(next));
    };
    query.addEventListener("change", onMedia);

    // A cheap poll while visible covers registry changes WebView2 misses;
    // it stops automatically because the window is hidden between uses.
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "visible") return;
      api.systemTheme().then(sync).catch(() => undefined);
    }, 20_000);

    return () => {
      disposed = true;
      query.removeEventListener("change", onMedia);
      window.clearInterval(timer);
    };
  }, [theme]);

  return theme;
}
