/** Pure helpers for a multi-photo camera session. Paths stay in capture order. */
export function appendCapturedPhoto(paths: readonly string[], path: string, limit: number) {
  const max = Math.max(1, Math.floor(Number.isFinite(limit) ? limit : 1));
  if (!path || paths.length >= max) return { paths: [...paths], complete: paths.length >= max };
  const next = [...paths, path];
  return { paths: next, complete: next.length >= max };
}

export function resolveCapturePaths(resultPath: string | null, paths: readonly string[]): string[] {
  if (!resultPath) return [];
  return paths.length ? [...paths] : [resultPath];
}
