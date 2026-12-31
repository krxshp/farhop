export type PaletteAction = {
  id: string;
  label: string;
  hint?: string;
};

type ActionPaletteProps = {
  actions: PaletteAction[];
  selectedIndex: number;
  onHover: (index: number) => void;
  onRun: (action: PaletteAction) => void;
};

export function ActionPalette({
  actions,
  selectedIndex,
  onHover,
  onRun,
}: ActionPaletteProps) {
  if (actions.length === 0) {
    return null;
  }

  return (
    <div
      className="border-t border-slate-200/80 bg-slate-50/90 px-2 py-2 dark:border-white/10 dark:bg-slate-900/80"
      data-testid="action-palette"
    >
      <p className="px-2 pb-1 text-[11px] uppercase tracking-[0.16em] text-slate-500 dark:text-slate-400">
        Actions
      </p>
      <ul role="listbox" aria-label="Device actions" className="space-y-0.5">
        {actions.map((action, index) => {
          const selected = index === selectedIndex;
          return (
            <li
              key={action.id}
              id={`palette-action-${action.id}`}
              role="option"
              aria-selected={selected}
              className={`flex cursor-pointer items-center justify-between rounded-lg px-2 py-1.5 text-sm ${
                selected
                  ? "bg-teal-600 text-white"
                  : "text-slate-700 hover:bg-slate-200/80 dark:text-slate-200 dark:hover:bg-white/10"
              }`}
              onMouseEnter={() => onHover(index)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => onRun(action)}
            >
              <span>{action.label}</span>
              {action.hint ? (
                <span
                  className={`text-[11px] ${
                    selected ? "text-teal-50" : "text-slate-400"
                  }`}
                >
                  {action.hint}
                </span>
              ) : null}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
