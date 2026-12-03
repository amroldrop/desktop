import { useCallback, useEffect, useState } from "react";
import { applyThemeClass, getStoredTheme, storeTheme } from "../services/theme";
import type { ThemeMode } from "../types/droplink";

export function useTheme(initialTheme?: ThemeMode) {
  const [theme, setThemeState] = useState<ThemeMode>(
    () => getStoredTheme() ?? initialTheme ?? "light",
  );
  const [resolvedTheme, setResolvedTheme] = useState<"light" | "dark">(() =>
    applyThemeClass(getStoredTheme() ?? initialTheme ?? "light"),
  );

  const setTheme = useCallback((next: ThemeMode) => {
    setThemeState(next);
    storeTheme(next);
    setResolvedTheme(applyThemeClass(next));
  }, []);

  const toggleTheme = useCallback(() => {
    setThemeState((prev) => {
      const currentResolved = applyThemeClass(prev);
      const next: ThemeMode = currentResolved === "dark" ? "light" : "dark";
      storeTheme(next);
      setResolvedTheme(applyThemeClass(next));
      return next;
    });
  }, []);

  useEffect(() => {
    if (initialTheme && !getStoredTheme()) {
      setTheme(initialTheme);
    }
  }, [initialTheme, setTheme]);

  useEffect(() => {
    setResolvedTheme(applyThemeClass(theme));
    if (theme !== "system" || typeof window.matchMedia !== "function") return;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = () => setResolvedTheme(applyThemeClass("system"));
    media.addEventListener("change", listener);
    return () => media.removeEventListener("change", listener);
  }, [theme]);

  return { theme, resolvedTheme, setTheme, toggleTheme };
}
