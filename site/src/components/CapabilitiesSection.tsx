import { HugeiconsIcon } from "@hugeicons/react";
import {
  CheckmarkCircle02Icon,
  CpuIcon,
  DatabaseIcon,
  Layers01Icon,
  Shield01Icon,
  Table01Icon,
} from "@hugeicons/core-free-icons";
import { useState } from "react";

import {
  GlassAccordion,
  GlassAccordionClose,
  GlassAccordionContent,
  GlassAccordionItem,
  GlassAccordionList,
  GlassAccordionNext,
  GlassAccordionPrevious,
  GlassAccordionTrigger,
} from "@/components/liquid-glass/glass-accordion";
import { GlassBadge } from "@/components/liquid-glass/glass-badge";
import { GlassTabs } from "@/components/liquid-glass/glass-tabs";
import { COPY, type Lang } from "@/data/content";

type WorkflowKey = "grid" | "sql" | "sync" | "security";

interface CapabilitiesSectionProps {
  lang: Lang;
}

export function CapabilitiesSection({ lang }: CapabilitiesSectionProps) {
  const [openArch, setOpenArch] = useState<string[]>(["metal"]);
  const [workflowTab, setWorkflowTab] = useState<WorkflowKey>("grid");
  const c = COPY[lang];

  const activePillarId = openArch[0] ?? "metal";
  const activePillar =
    c.bento.archPillars.find((p) => p.value === activePillarId) ??
    c.bento.archPillars[0];

  const panels = c.workflow.panels[workflowTab];

  const tabIcons = {
    grid: <HugeiconsIcon icon={Table01Icon} />,
    sql: <HugeiconsIcon icon={DatabaseIcon} />,
    sync: <HugeiconsIcon icon={Layers01Icon} />,
    security: <HugeiconsIcon icon={Shield01Icon} />,
  };

  return (
    <section id="capabilities">
      {/* Part A: Full-bleed Monochrome Architectural Band with GlassAccordion (pills) + Synced Stage */}
      <div className="relative w-full overflow-hidden py-20 sm:py-24">
        <div className="relative z-10 mx-auto max-w-6xl px-5">
          <div className="mx-auto max-w-2xl text-center">
            <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
              {c.bento.eyebrow}
            </p>
            <h2 className="mt-3 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-5xl dark:text-white">
              {c.bento.title}
            </h2>
            <p className="mt-4 text-base leading-relaxed text-neutral-600 dark:text-neutral-400">
              {c.bento.desc}
            </p>
          </div>

          <div className="mt-12 grid grid-cols-1 items-center gap-10 lg:grid-cols-12">
            {/* Left: Apple-style GlassAccordion Pills over fine monochrome 1px architectural grid */}
            <div className="lg:col-span-6">
              <GlassAccordion
                value={openArch}
                onValueChange={(next) => setOpenArch(next)}
                className="relative flex min-h-[26rem] items-center justify-center gap-3 px-2 sm:gap-5"
              >
                <div className="flex shrink-0 flex-col gap-4">
                  <GlassAccordionPrevious aria-label={c.bento.prevLabel} />
                  <GlassAccordionNext aria-label={c.bento.nextLabel} />
                </div>

                <GlassAccordionList aria-label={c.bento.listLabel}>
                  {c.bento.archPillars.map((pillar) => (
                    <GlassAccordionItem key={pillar.value} value={pillar.value}>
                      <GlassAccordionTrigger>{pillar.pillTitle}</GlassAccordionTrigger>
                      <GlassAccordionContent>
                        <p className="text-[15px] leading-relaxed">
                          <span className="font-semibold">{pillar.lead}</span>{" "}
                          {pillar.text}
                        </p>
                      </GlassAccordionContent>
                    </GlassAccordionItem>
                  ))}
                </GlassAccordionList>

                <GlassAccordionClose
                  aria-label={c.bento.closeLabel}
                  className="absolute end-2 top-2"
                />
              </GlassAccordion>
            </div>

            {/* Right: Synchronized Clean Monochrome Architectural Stage */}
            <div className="lg:col-span-6">
              <div className="rounded-[28px] border border-black/[0.08] bg-white p-7 shadow-xs sm:p-9 dark:border-white/[0.08] dark:bg-[#141418]">
                <div className="inline-flex items-center gap-2 rounded-full bg-neutral-950/[0.05] px-3 py-1 text-xs font-semibold text-neutral-800 dark:bg-white/[0.08] dark:text-neutral-200">
                  <HugeiconsIcon
                    icon={
                      activePillar.value === "mcp" || activePillar.value === "policy"
                        ? Shield01Icon
                        : CpuIcon
                    }
                    className="size-3.5"
                  />
                  <span>{activePillar.badge}</span>
                </div>

                <h3 className="mt-4 text-2xl font-semibold tracking-[-0.02em] text-neutral-950 dark:text-white">
                  {activePillar.stageTitle}
                </h3>
                <p className="mt-2 text-sm leading-relaxed text-neutral-600 dark:text-neutral-400">
                  {activePillar.stageSub}
                </p>

                <div className="mt-7 space-y-2.5 rounded-2xl border border-black/[0.06] bg-[#f4f4f6] p-4 dark:border-white/[0.08] dark:bg-[#0b0b0e]">
                  {activePillar.rows.map((row) => (
                    <div
                      key={row.label}
                      className="flex items-center justify-between gap-3 rounded-xl bg-white px-4 py-3 text-xs shadow-xs dark:bg-[#18181d]"
                    >
                      <div className="min-w-0">
                        <div className="text-[11px] font-medium text-neutral-500 dark:text-neutral-400">
                          {row.label}
                        </div>
                        <div className="mt-0.5 truncate text-[13px] font-semibold text-neutral-900 dark:text-white">
                          {row.val}
                        </div>
                      </div>
                      <span className="shrink-0 rounded-md border border-black/[0.08] bg-[#f4f4f6] px-2.5 py-1 font-mono text-[11px] font-semibold text-neutral-800 dark:border-white/10 dark:bg-white/[0.06] dark:text-neutral-200">
                        {row.tag}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* Part B: Interactive 4-Pillar Workflow Spotlight powered by GlassTabs */}
      <div className="mx-auto max-w-6xl px-5 py-20 sm:py-24">
        <div className="mx-auto max-w-2xl text-center">
          <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
            {c.workflow.eyebrow}
          </p>
          <h2 className="mt-3 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-4xl dark:text-white">
            {c.workflow.title}
          </h2>
        </div>

        {/* Clean architectural grid-free backdrop so GlassTabs lens bends hexagonal pattern */}
        <div className="relative isolate mt-8 flex justify-center py-2">
          <GlassTabs
            aria-label={c.workflow.eyebrow}
            size="lg"
            value={workflowTab}
            onValueChange={(v) => setWorkflowTab(v)}
            options={c.workflow.tabs.map((tab) => ({
              value: tab.value as WorkflowKey,
              label: tab.label,
              icon: tabIcons[tab.value as WorkflowKey],
            }))}
          />
        </div>

        <div className="mt-8 grid grid-cols-1 gap-6 md:grid-cols-2">
          {panels.map((panel) => (
            <div
              key={panel.title}
              className="relative flex flex-col justify-between rounded-[28px] border border-black/[0.08] bg-white p-7 shadow-xs sm:p-8 dark:border-white/[0.08] dark:bg-[#141418]"
            >
              {/* Single GlassBadge on the entire site — monochrome pill "New" on the v0.1.20 Table Designer card */}
              {panel.isNew && (
                <GlassBadge className="absolute -top-2.5 right-6 bg-neutral-950 text-white dark:bg-white dark:text-neutral-950">
                  New
                </GlassBadge>
              )}

              <div>
                <span className="inline-block rounded-full bg-neutral-100 px-3 py-1 text-xs font-semibold text-neutral-700 dark:bg-white/10 dark:text-neutral-200">
                  {panel.tag}
                </span>
                <h3 className="mt-4 text-xl font-semibold tracking-[-0.02em] text-neutral-950 sm:text-2xl dark:text-white">
                  {panel.title}
                </h3>
                <p className="mt-3 text-sm leading-relaxed text-neutral-600 sm:text-base dark:text-neutral-400">
                  {panel.desc}
                </p>
              </div>

              <ul className="mt-6 space-y-2.5 border-t border-black/[0.06] pt-5 dark:border-white/[0.08]">
                {panel.bullets.map((bullet) => (
                  <li
                    key={bullet}
                    className="flex items-center gap-2.5 text-sm font-medium text-neutral-800 dark:text-neutral-200"
                  >
                    <HugeiconsIcon
                      icon={CheckmarkCircle02Icon}
                      className="size-4 shrink-0 text-neutral-900 dark:text-neutral-100"
                    />
                    <span>{bullet}</span>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
