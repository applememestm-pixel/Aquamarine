export const THEME_CARDS_PER_PAGE = 6;

export function paginateThemeOptions<T>(options: readonly T[]): T[][] {
  return Array.from(
    { length: Math.ceil(options.length / THEME_CARDS_PER_PAGE) },
    (_, page) => options.slice(page * THEME_CARDS_PER_PAGE, (page + 1) * THEME_CARDS_PER_PAGE),
  );
}
