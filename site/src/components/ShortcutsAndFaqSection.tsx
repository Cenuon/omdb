import { Fragment } from "react";

import {
  GlassAccordion,
  GlassAccordionContent,
  GlassAccordionItem,
  GlassAccordionTrigger,
} from "@/components/liquid-glass/glass-accordion";
import {
  COPY,
  FAQ_ITEMS,
  KEYBOARD_SHORTCUTS,
  THEME_SWATCHES,
  type Lang,
} from "@/data/content";

interface ShortcutsAndFaqSectionProps {
  lang: Lang;
}

export function ShortcutsAndFaqSection({ lang }: ShortcutsAndFaqSectionProps) {
  const c = COPY[lang];
  const isZh = lang === "zh-CN";

  return (
    <section id="shortcuts" className="py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-5">
        <div className="grid grid-cols-1 gap-10 lg:grid-cols-12 lg:items-start">
          {/* Left: Plain Apple Panel for Keyboard Shortcuts + Theme Studio */}
          <div className="rounded-[28px] border border-black/[0.08] bg-white p-7 shadow-xs sm:p-9 lg:col-span-6 dark:border-white/[0.08] dark:bg-[#141418]">
            <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
              {c.shortcuts.keysEyebrow}
            </p>
            <h2 className="mt-2.5 text-2xl font-semibold tracking-[-0.02em] text-neutral-950 sm:text-3xl dark:text-white">
              {c.shortcuts.keysTitle}
            </h2>
            <p className="mt-2.5 text-sm leading-relaxed text-neutral-600 dark:text-neutral-400">
              {c.shortcuts.keysDesc}
            </p>

            <div className="mt-6 divide-y divide-black/[0.06] dark:divide-white/[0.08]">
              {KEYBOARD_SHORTCUTS.map((sc) => (
                <div
                  key={sc.en}
                  className="flex items-center justify-between gap-4 py-2.5 text-sm"
                >
                  <span className="text-neutral-700 dark:text-neutral-300">
                    {isZh ? sc.zh : sc.en}
                  </span>
                  <span className="flex shrink-0 items-center gap-1">
                    {sc.keys.map((key, idx) => (
                      <Fragment key={key + idx}>
                        {idx > 0 && (
                          <span className="text-xs text-neutral-400">+</span>
                        )}
                        <kbd className="rounded-md border border-black/15 bg-[#f5f5f7] px-2 py-0.5 font-mono text-[11px] font-semibold text-neutral-800 dark:border-white/15 dark:bg-white/[0.08] dark:text-neutral-200">
                          {key}
                        </kbd>
                      </Fragment>
                    ))}
                  </span>
                </div>
              ))}
            </div>

            <div className="mt-7 grid grid-cols-2 gap-2.5 sm:grid-cols-3">
              {THEME_SWATCHES.map((sw) => (
                <div
                  key={sw.name}
                  className="rounded-xl border border-black/[0.06] bg-[#f5f5f7] p-2.5 dark:border-white/[0.08] dark:bg-white/[0.04]"
                >
                  <div className="flex items-center gap-1.5">
                    {sw.colors.map((hex) => (
                      <span
                        key={hex}
                        className="size-3.5 rounded-full border border-black/15 dark:border-white/20"
                        style={{ backgroundColor: hex }}
                      />
                    ))}
                  </div>
                  <div className="mt-2 truncate text-[11px] font-semibold text-neutral-800 dark:text-neutral-200">
                    {sw.name}
                  </div>
                </div>
              ))}
            </div>

            <p className="mt-4 rounded-xl border border-black/[0.06] bg-[#f4f4f6] px-4 py-3 text-xs leading-relaxed text-neutral-700 dark:border-white/[0.08] dark:bg-white/[0.05] dark:text-neutral-300">
              {c.shortcuts.importNote}
            </p>
          </div>

          {/* Right: FAQ powered by GlassAccordion variant="tiles" over faded 1px DOM grid */}
          <div className="lg:col-span-6">
            <div className="px-1">
              <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
                {c.shortcuts.faqEyebrow}
              </p>
              <h2 className="mt-2.5 text-2xl font-semibold tracking-[-0.02em] text-neutral-950 sm:text-3xl dark:text-white">
                {c.shortcuts.faqTitle}
              </h2>
            </div>

            <div className="relative isolate mt-6 flex min-h-[28rem] items-center justify-center overflow-hidden rounded-[28px] p-4 sm:p-6">
              <GlassAccordion
                variant="tiles"
                defaultValue={["native"]}
                className="w-full max-w-lg"
              >
                {FAQ_ITEMS.map((item) => (
                  <GlassAccordionItem key={item.value} value={item.value}>
                    <GlassAccordionTrigger>
                      {isZh ? item.zhQ : item.enQ}
                    </GlassAccordionTrigger>
                    <GlassAccordionContent>
                      {isZh ? item.zhA : item.enA}
                    </GlassAccordionContent>
                  </GlassAccordionItem>
                ))}
              </GlassAccordion>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
