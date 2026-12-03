// Material 3 colours. Every colour role (primary, surface containers, outline…) comes from
// one seed colour through Google's colour algorithm, the way Android builds "Material You"
// themes. The roles become CSS variables named like the M3 tokens: --md-primary,
// --md-surface-container-low, and so on.
import { argbFromHex, Hct, hexFromArgb, MaterialDynamicColors as C, SchemeTonalSpot, type DynamicColor } from "@material/material-color-utilities";

/** Accent colours to pick from in Settings › Appearance. Emerald's own green comes first. */
export const SEEDS = {
  emerald: "#2fb583",
  ocean: "#3a7bd5",
  violet: "#8e6cd8",
  rose: "#d9607e",
  amber: "#d89a2b",
  slate: "#6b7c8f",
} as const;
export type Seed = keyof typeof SEEDS;

const ROLES: Record<string, DynamicColor> = {
  primary: C.primary,
  "on-primary": C.onPrimary,
  "primary-container": C.primaryContainer,
  "on-primary-container": C.onPrimaryContainer,
  "inverse-primary": C.inversePrimary,
  secondary: C.secondary,
  "on-secondary": C.onSecondary,
  "secondary-container": C.secondaryContainer,
  "on-secondary-container": C.onSecondaryContainer,
  tertiary: C.tertiary,
  "on-tertiary": C.onTertiary,
  "tertiary-container": C.tertiaryContainer,
  "on-tertiary-container": C.onTertiaryContainer,
  error: C.error,
  "on-error": C.onError,
  "error-container": C.errorContainer,
  "on-error-container": C.onErrorContainer,
  surface: C.surface,
  "on-surface": C.onSurface,
  "on-surface-variant": C.onSurfaceVariant,
  "surface-container-lowest": C.surfaceContainerLowest,
  "surface-container-low": C.surfaceContainerLow,
  "surface-container": C.surfaceContainer,
  "surface-container-high": C.surfaceContainerHigh,
  "surface-container-highest": C.surfaceContainerHighest,
  "inverse-surface": C.inverseSurface,
  "inverse-on-surface": C.inverseOnSurface,
  outline: C.outline,
  "outline-variant": C.outlineVariant,
  scrim: C.scrim,
  shadow: C.shadow,
};

const cache = new Map<string, Record<string, string>>();

/** The M3 colour roles for a seed, light or dark. */
export function roles(seed: string, dark: boolean): Record<string, string> {
  const key = `${seed}/${dark}`;
  let r = cache.get(key);
  if (!r) {
    const scheme = new SchemeTonalSpot(Hct.fromInt(argbFromHex(seed)), dark, 0);
    r = Object.fromEntries(Object.entries(ROLES).map(([name, c]) => [name, hexFromArgb(c.getArgb(scheme))]));
    cache.set(key, r);
  }
  return r;
}

/** Put the colour roles on the page and colour Android's status bar to match. */
export function applyTheme(seed: Seed, dark: boolean) {
  const r = roles(SEEDS[seed] ?? SEEDS.emerald, dark);
  const root = document.documentElement;
  for (const [name, value] of Object.entries(r)) root.style.setProperty(`--md-${name}`, value);
  root.dataset.theme = dark ? "dark" : "light";
  let meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (!meta) {
    meta = document.createElement("meta");
    meta.name = "theme-color";
    document.head.appendChild(meta);
  }
  meta.content = r.surface;
}
