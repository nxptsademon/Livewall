import { ChevronDown, FilePlus2, FolderPlus, Globe, Search, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { useT } from "@/i18n";
import { useLibraryStore, type SortKey } from "@/store/library";
import { useUiStore } from "@/store/ui";
import { addUrl, importFiles, importFolder } from "@/utils/actions";
import { cn } from "@/utils/format";
import type { WallpaperKind } from "@/utils/types";

import { Button } from "../ui/Button";
import { Select } from "../ui/Field";
import { KIND_LABEL, KIND_ORDER, kindIcon } from "./kinds";

export function LibraryToolbar({ tags }: { tags: string[] }) {
  const t = useT();
  const search = useLibraryStore((s) => s.search);
  const setSearch = useLibraryStore((s) => s.setSearch);
  const kind = useLibraryStore((s) => s.kind);
  const setKind = useLibraryStore((s) => s.setKind);
  const tag = useLibraryStore((s) => s.tag);
  const setTag = useLibraryStore((s) => s.setTag);
  const sort = useLibraryStore((s) => s.sort);
  const setSort = useLibraryStore((s) => s.setSort);
  const cardSize = useLibraryStore((s) => s.cardSize);
  const setCardSize = useLibraryStore((s) => s.setCardSize);
  const openMenu = useUiStore((s) => s.openMenu);
  const searchRef = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(search);

  // Filter as the user types, without re-filtering on every keystroke.
  useEffect(() => {
    const timer = window.setTimeout(() => setSearch(draft), 120);
    return () => window.clearTimeout(timer);
  }, [draft, setSearch]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey && event.key.toLowerCase() === "f") || (event.key === "/" && !isTyping(event))) {
        event.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const sorts: { value: SortKey; label: string }[] = [
    { value: "added", label: t("sort.added") },
    { value: "title", label: t("sort.title") },
    { value: "used", label: t("sort.used") },
    { value: "popular", label: t("sort.popular") },
    { value: "size", label: t("sort.size") },
  ];

  const kinds: (WallpaperKind | "all")[] = ["all", ...KIND_ORDER];

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        <div className="relative max-w-md min-w-52 flex-1">
          <Search size={15} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-subtle" />
          <input
            ref={searchRef}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                setDraft("");
                searchRef.current?.blur();
              }
            }}
            placeholder={`${t("library.search")}  (Ctrl+F)`}
            spellCheck={false}
            className="h-9 w-full rounded-lg border border-line bg-panel pr-8 pl-9 text-sm text-fg outline-none placeholder:text-subtle transition-colors hover:bg-hover focus:border-accent focus:bg-panel-solid"
          />
          {draft && (
            <button
              type="button"
              onClick={() => setDraft("")}
              aria-label={t("action.reset")}
              className="absolute top-1/2 right-2 -translate-y-1/2 rounded p-0.5 text-subtle hover:text-fg"
            >
              <X size={14} />
            </button>
          )}
        </div>

        <Select className="shrink-0" value={sort} onChange={(event) => setSort(event.target.value as SortKey)} aria-label={t("library.sort")}>
          {sorts.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </Select>

        {tags.length > 0 && (
          <Select
            value={tag ?? ""}
            onChange={(event) => setTag(event.target.value || null)}
            aria-label={t("info.tags")}
            className="max-w-40 shrink-0"
          >
            <option value="">{t("library.anyTag")}</option>
            {tags.map((name) => (
              <option key={name} value={name}>
                #{name}
              </option>
            ))}
          </Select>
        )}

        <input
          type="range"
          min={150}
          max={360}
          step={10}
          value={cardSize}
          onChange={(event) => setCardSize(Number(event.target.value))}
          aria-label={t("library.cardSize")}
          title={t("library.cardSize")}
          className="lw-slider ml-auto w-24 shrink-0"
          style={{ "--fill": `${((cardSize - 150) / 210) * 100}%` } as React.CSSProperties}
        />

        <Button
          variant="primary"
          onClick={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            openMenu(rect.right - 236, rect.bottom + 6, [
              { label: t("library.importFiles"), icon: <FilePlus2 size={15} />, onSelect: () => void importFiles() },
              { label: t("library.importFolder"), icon: <FolderPlus size={15} />, onSelect: () => void importFolder() },
              { label: t("library.addUrl"), icon: <Globe size={15} />, onSelect: () => void addUrl() },
            ]);
          }}
        >
          {t("library.import")}
          <ChevronDown size={15} className="-mr-1" />
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {kinds.map((k) => (
          <button
            key={k}
            type="button"
            onClick={() => setKind(k)}
            className={cn(
              "flex h-7 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors",
              kind === k
                ? "border-accent bg-accent text-accent-contrast"
                : "border-line bg-panel text-muted hover:bg-hover hover:text-fg",
            )}
          >
            {k !== "all" && kindIcon(k, 12)}
            {k === "all" ? t("kind.all") : t(KIND_LABEL[k])}
          </button>
        ))}
      </div>
    </div>
  );
}

export function isTyping(event: KeyboardEvent): boolean {
  const target = event.target as HTMLElement | null;
  return !!target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable);
}
