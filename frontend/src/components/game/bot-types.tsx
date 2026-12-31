/** Which bot is behind each name, such as "Mia · Counter". */
export function BotTypes({ names, strategies }: { names: string[]; strategies: (string | null)[] }) {
  if (!strategies.some((s) => s)) return null;
  return (
    <ul aria-label="Bots at this table" className="mt-2 flex flex-wrap gap-x-4 gap-y-0.5 text-sm">
      {strategies.map(
        (strategy, i) =>
          strategy && (
            <li key={i} className="min-w-0 wrap-anywhere">
              {names[i]}
              <span className="text-xs text-muted-foreground">
                <span aria-hidden> · </span>
                <span className="sr-only">, </span>
                {strategy}
              </span>
            </li>
          ),
      )}
    </ul>
  );
}
