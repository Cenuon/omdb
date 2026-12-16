import { HugeiconsIcon } from "@hugeicons/react";
import {
  CpuIcon,
  DatabaseIcon,
  FlashIcon,
  Layers01Icon,
} from "@hugeicons/core-free-icons";
import { useMemo, useState } from "react";

import { GlassButton } from "@/components/liquid-glass/glass-button";
import { GlassSearch, type GlassSearchLayer } from "@/components/liquid-glass/glass-search";
import { toast } from "@/components/liquid-glass/glass-toast";
import { COPY, type Lang } from "@/data/content";
import { CATEGORIES, DATA_SOURCES, type CategoryId } from "@/data/sources";

interface SourcesSectionProps {
  lang: Lang;
}

export function SourcesSection({ lang }: SourcesSectionProps) {
  const [activeCategory, setActiveCategory] = useState<CategoryId>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [expanded, setExpanded] = useState(false);
  const [highlightedSource, setHighlightedSource] = useState<string | null>(null);

  const c = COPY[lang];
  const isZh = lang === "zh-CN";

  const catLabelMap = useMemo(
    () => Object.fromEntries(CATEGORIES.map((cat) => [cat.id, isZh ? cat.zh : cat.en])),
    [isZh],
  );

  const counts = useMemo(() => {
    const map: Record<string, number> = { all: DATA_SOURCES.length };
    for (const s of DATA_SOURCES) {
      map[s.cat] = (map[s.cat] || 0) + 1;
    }
    return map;
  }, []);

  // Build 4 layers for GlassSearch so all 4 bud out cleanly as droplets
  const searchLayers = useMemo<GlassSearchLayer[]>(() => {
    const toItems = (items: typeof DATA_SOURCES) =>
      items.map((s) => ({
        value: s.name,
        label: s.name,
        description: catLabelMap[s.cat],
        keywords: s.zhAlias.split(/\s+/).filter(Boolean),
      }));

    return [
      {
        value: "sql",
        label: isZh ? "关系型" : "SQL",
        icon: <HugeiconsIcon icon={DatabaseIcon} />,
        items: toItems(DATA_SOURCES.filter((s) => s.cat === "sql")),
      },
      {
        value: "olap",
        label: "OLAP",
        icon: <HugeiconsIcon icon={Layers01Icon} />,
        items: toItems(DATA_SOURCES.filter((s) => s.cat === "olap")),
      },
      {
        value: "dist",
        label: isZh ? "分布式" : "Enterprise",
        icon: <HugeiconsIcon icon={CpuIcon} />,
        items: toItems(DATA_SOURCES.filter((s) => s.cat === "dist")),
      },
      {
        value: "other",
        label: isZh ? "KV / 向量 / 时序" : "KV / AI / TS",
        icon: <HugeiconsIcon icon={FlashIcon} />,
        items: toItems(
          DATA_SOURCES.filter(
            (s) => s.cat !== "sql" && s.cat !== "olap" && s.cat !== "dist",
          ),
        ),
      },
    ];
  }, [catLabelMap, isZh]);

  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return DATA_SOURCES.filter((item) => {
      if (activeCategory !== "all" && item.cat !== activeCategory) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.zhAlias.toLowerCase().includes(q) ||
        (catLabelMap[item.cat] || "").toLowerCase().includes(q)
      );
    });
  }, [activeCategory, catLabelMap, searchQuery]);

  const isLimited = activeCategory === "all" && !searchQuery.trim() && !expanded;
  const visible = isLimited ? filtered.slice(0, 30) : filtered;

  return (
    <section id="datasources" className="py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-5">
        <div className="mx-auto max-w-2xl text-center">
          <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
            {c.sources.eyebrow}
          </p>
          <h2 className="mt-3 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-5xl dark:text-white">
            {c.sources.title}
          </h2>
          <p className="mt-4 text-base leading-relaxed text-neutral-600 dark:text-neutral-400">
            {c.sources.desc}
          </p>
        </div>

        {/* GlassSearch staged directly over the hexagonal SVG pattern */}
        <div className="relative isolate mx-auto mt-10 flex h-56 w-full max-w-2xl items-center justify-center overflow-visible">
          <GlassSearch
            label={c.sources.searchLabel}
            placeholder={c.sources.searchPlaceholder}
            empty={c.sources.emptySearch}
            layers={searchLayers}
            limit={6}
            className="w-full max-w-lg"
            onQueryChange={(q) => setSearchQuery(q)}
            onAction={(item) => {
              const matched = DATA_SOURCES.find((s) => s.name === item.value);
              if (matched) {
                setActiveCategory(matched.cat);
                setExpanded(true);
                setHighlightedSource(matched.name);
                setSearchQuery("");
                toast.info(c.sources.toastLocated, {
                  description: `${matched.name} · ${catLabelMap[matched.cat]}`,
                });
              }
            }}
          />
        </div>

        {/* Plain Apple Category Filter Strip */}
        <div
          className="mt-2 flex flex-wrap items-center justify-center gap-2"
          role="tablist"
          aria-label={isZh ? "数据源分类筛选" : "Data Source Categories"}
        >
          {CATEGORIES.map((cat) => {
            const active = activeCategory === cat.id;
            return (
              <button
                key={cat.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => {
                  setActiveCategory(cat.id);
                  setHighlightedSource(null);
                }}
                className={`inline-flex items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                  active
                    ? "border-neutral-950 bg-neutral-950 text-white dark:border-white dark:bg-white dark:text-neutral-950"
                    : "border-black/10 bg-white text-neutral-700 hover:border-black/25 hover:text-neutral-950 dark:border-white/10 dark:bg-[#141418] dark:text-neutral-300 dark:hover:border-white/25 dark:hover:text-white"
                }`}
              >
                <span>{isZh ? cat.zh : cat.en}</span>
                <span className={active ? "opacity-80" : "opacity-55"}>
                  {counts[cat.id] || 0}
                </span>
              </button>
            );
          })}
        </div>

        {/* 104 Data Sources Grid */}
        <div className="mt-8 grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-5 lg:grid-cols-6">
          {visible.map((item) => {
            const isHighlighted = highlightedSource === item.name;
            return (
              <div
                key={item.name}
                className={`flex items-center gap-3 rounded-2xl border bg-white p-3 transition-all dark:bg-[#141418] ${
                  isHighlighted
                    ? "border-neutral-900 ring-2 ring-neutral-900/15 dark:border-white dark:ring-white/25"
                    : "border-black/[0.07] dark:border-white/[0.08]"
                }`}
              >
                <div
                  className={`flex size-9 shrink-0 items-center justify-center rounded-xl border ${
                    item.darkTile
                      ? "border-neutral-800 bg-neutral-900"
                      : "border-black/[0.06] bg-[#f5f5f7] dark:border-white/10 dark:bg-white/[0.06]"
                  }`}
                >
                  <img
                    src={`./assets/db-icons/${item.icon}.svg`}
                    alt={item.name}
                    loading="lazy"
                    width={18}
                    height={18}
                    className="size-[18px] object-contain"
                  />
                </div>
                <div className="min-w-0">
                  <div
                    className="truncate text-[13px] font-semibold text-neutral-900 dark:text-white"
                    title={item.name}
                  >
                    {item.name}
                  </div>
                  <div className="truncate text-[11px] text-neutral-500 dark:text-neutral-400">
                    {catLabelMap[item.cat]}
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        <div className="mt-8 flex flex-wrap items-center justify-between gap-4 border-t border-black/[0.06] pt-6 dark:border-white/[0.08]">
          <span className="text-sm font-medium text-neutral-600 dark:text-neutral-400">
            {c.sources.showing(visible.length, filtered.length, DATA_SOURCES.length)}
          </span>

          {activeCategory === "all" && !searchQuery.trim() && (
            <GlassButton
              size="md"
              material="clear"
              onClick={() => setExpanded((prev) => !prev)}
            >
              {expanded ? c.sources.collapse : c.sources.expandAll}
            </GlassButton>
          )}
        </div>
      </div>
    </section>
  );
}
