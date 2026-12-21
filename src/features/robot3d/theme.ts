// The theme's colours for the 3D view, read from the page's CSS variables. OWNER: ui-robot3d.
import * as THREE from "three";
import type { CellColours } from "./cellScene";

/** A colour of the theme, from a CSS variable of `el` (hex or rgb/rgba). */
export function themeColour(el: Element, name: string, fallback: string): { colour: THREE.Color; alpha: number } {
  const text = getComputedStyle(el).getPropertyValue(name).trim() || fallback;
  const rgba = text.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+))?\s*\)$/);
  if (rgba) {
    const [r, g, b] = [rgba[1], rgba[2], rgba[3]].map((v) => Number(v) / 255);
    return { colour: new THREE.Color().setRGB(r, g, b, THREE.SRGBColorSpace), alpha: rgba[4] != null ? Number(rgba[4]) : 1 };
  }
  // CSS minification can turn rgba(0,0,0,.2) into #0003.
  // Three accepts RGB hex strings only, so split off the alpha channel.
  if (/^#(?:[a-f\d]{4}|[a-f\d]{8})$/i.test(text)) {
    const hex = text.length === 5 ? text.slice(1).replace(/./g, "$&$&") : text.slice(1);
    return { colour: new THREE.Color("#" + hex.slice(0, 6)), alpha: parseInt(hex.slice(6), 16) / 255 };
  }
  try {
    return { colour: new THREE.Color(text), alpha: 1 };
  } catch {
    return { colour: new THREE.Color(fallback), alpha: 1 };
  }
}

/** Is the page dark now (the theme chosen in Settings, else the system's)? */
export function darkTheme(): boolean {
  const chosen = document.documentElement.dataset.theme;
  if (chosen) return chosen === "dark";
  return globalThis.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;
}

/** The theme's colours for the cell. */
export function cellColours(el: Element): CellColours {
  return {
    accent: themeColour(el, "--accent", "#2563eb").colour,
    danger: themeColour(el, "--danger", "#dc2626").colour,
    warning: themeColour(el, "--warning", "#d97706").colour,
    belt: themeColour(el, "--text-3", "#8a8f99").colour,
    camera: themeColour(el, "--text-2", "#5b616e").colour,
    line: themeColour(el, "--border-strong", "#9aa0aa").colour,
    dark: darkTheme(),
  };
}
