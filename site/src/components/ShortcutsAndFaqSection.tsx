import {
  GlassAccordion,
  GlassAccordionContent,
  GlassAccordionItem,
  GlassAccordionTrigger,
} from "@/components/liquid-glass/glass-accordion";
import { COPY, FAQ_ITEMS, type Lang } from "@/data/content";

interface ShortcutsAndFaqSectionProps {
  lang: Lang;
}

export function ShortcutsAndFaqSection({ lang }: ShortcutsAndFaqSectionProps) {
  const c = COPY[lang];
  const isZh = lang === "zh-CN";

  return (
    <section id="faq" className="py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-5">
        <div className="mx-auto max-w-2xl text-center">
          <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
            {c.shortcuts.faqEyebrow}
          </p>
          <h2 className="mt-3 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-5xl dark:text-white">
            {c.shortcuts.faqTitle}
          </h2>
        </div>

        <div className="mt-10">
          <GlassAccordion
            variant="tiles"
            defaultValue={["native"]}
            tint={0.36}
            blur={3}
            className="w-full"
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
    </section>
  );
}
