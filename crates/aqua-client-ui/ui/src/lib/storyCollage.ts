export type CollageCount = 2 | 3 | 4;
export type CollageCell = { x: number; y: number; width: number; height: number };

/** Normalized, non-overlapping cells in portrait story space (9:16). */
export function collageCells(count: CollageCount): CollageCell[] {
  if (count === 2) return [
    { x: 0, y: 0, width: .5, height: 1 },
    { x: .5, y: 0, width: .5, height: 1 },
  ];
  if (count === 3) return [
    { x: 0, y: 0, width: .5, height: 1 },
    { x: .5, y: 0, width: .5, height: .5 },
    { x: .5, y: .5, width: .5, height: .5 },
  ];
  return [
    { x: 0, y: 0, width: .5, height: .5 },
    { x: .5, y: 0, width: .5, height: .5 },
    { x: 0, y: .5, width: .5, height: .5 },
    { x: .5, y: .5, width: .5, height: .5 },
  ];
}

export function firstEmptyCollageCell(paths: readonly (string | null)[]) {
  const index = paths.findIndex((path) => !path);
  return index < 0 ? null : index;
}
