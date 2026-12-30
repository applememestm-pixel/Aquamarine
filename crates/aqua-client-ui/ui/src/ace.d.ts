declare module "@applememestm-pixel/ace" {
  type Mode = "light" | "dark";
  type Tokens = Record<string, string>;
  type Palette = Record<"bg" | "bar" | "surface" | "raised" | "text" | "muted" | "accent" | "secondary" | "line" | "lineStrong" | "active", string>;
  export const acePresets: readonly { id: string; mode: Mode }[];
  export function defaultColors(mode: Mode, palette: string): Palette;
  export function resolveAce(layer: { version: 1; tokens: Tokens }): Tokens;
  export function exportAcePackage(
    name: string, tokens: Tokens, background?: Uint8Array | null, font?: Uint8Array | null,
    icon?: Uint8Array | null, colors?: Partial<Record<Mode, Partial<Palette>>>, layout?: { radius?: number },
  ): Blob;
  export function importAcePackage(file: Blob): Promise<{
    name: string;
    tokens: Tokens;
    colors?: Partial<Record<Mode, Partial<Palette>>>;
    layout?: { radius?: number };
    background?: Uint8Array<ArrayBuffer>;
    font?: Uint8Array<ArrayBuffer>;
  }>;
}
