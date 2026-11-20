import type { ReactNode } from "react";

interface PageHeaderProps {
  title: string;
  /** Time-range picker or filters that scope the whole page. */
  controls?: ReactNode;
  /** The page's one primary action. */
  action?: ReactNode;
}

export function PageHeader({ title, controls, action }: PageHeaderProps) {
  return (
    // The rule runs the full width; the title and controls keep to the content's.
    <header className="border-b border-rule">
      <div className="flex min-h-14 max-w-[84rem] flex-wrap items-center gap-x-4 gap-y-2 px-6 py-3">
        <h1 tabIndex={-1} className="m-0 mr-auto text-title font-semibold text-ink outline-none">{title}</h1>
        {controls}
        {action}
      </div>
    </header>
  );
}
