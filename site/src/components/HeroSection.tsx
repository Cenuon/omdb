import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowUpRight01Icon, Download01Icon, GithubIcon } from "@hugeicons/core-free-icons";

import { GlassBadge } from "@/components/liquid-glass/glass-badge";
import { GlassButton } from "@/components/liquid-glass/glass-button";
import { GlassTabs } from "@/components/liquid-glass/glass-tabs";
import {
  COPY,
  SCREENSHOTS,
  type ClientOS,
  type Lang,
  type ShotId,
} from "@/data/content";

interface HeroSectionProps {
  lang: Lang;
  version: string;
  detectedOS: ClientOS;
  activeShot: ShotId;
  onSelectShot: (id: ShotId) => void;
}

const FEATURED_TAB_SHOTS: ShotId[] = [
  "theme-05",
  "theme-02",
  "theme-01",
  "theme-03",
  "theme-04",
];

export function HeroSection({
  lang,
  version,
  detectedOS,
  activeShot,
  onSelectShot,
}: HeroSectionProps) {
  const c = COPY[lang];
  const isZh = lang === "zh-CN";
  const currentShot = SCREENSHOTS.find((s) => s.id === activeShot) ?? SCREENSHOTS[0];

  const downloadLabelMap: Record<ClientOS, string> = {
    "macos-arm64": isZh ? `下载 macOS 版 (v${version})` : `Download for macOS (v${version})`,
    "macos-x64": isZh ? `下载 macOS Intel 版 (v${version})` : `Download for macOS Intel (v${version})`,
    "windows-x64": isZh ? `下载 Windows 版 (v${version})` : `Download for Windows (v${version})`,
    "linux-x64": isZh ? `下载 Linux 版 (v${version})` : `Download for Linux (v${version})`,
  };

  const tabValue = FEATURED_TAB_SHOTS.includes(activeShot)
    ? activeShot
    : FEATURED_TAB_SHOTS[0];
  const tabOptions = FEATURED_TAB_SHOTS.map((id) => {
    const meta = SCREENSHOTS.find((s) => s.id === id)!;
    return {
      value: meta.id,
      label: isZh ? meta.zhShort : meta.enShort,
    };
  });

  return (
    <section
      id="showcase"
      className="relative min-h-[calc(100vh-4rem)] w-full overflow-hidden pt-14 pb-20 sm:pt-20 sm:pb-24"
    >
      <div className="relative z-10 mx-auto max-w-6xl px-5">
        <div className="relative isolate mx-auto max-w-3xl text-center">

          <div className="relative inline-flex items-center gap-3">
            <GlassBadge
              className="bg-neutral-950 text-white dark:bg-white dark:text-neutral-950"
              dotColor="#94a3b8"
            >
              {version}
            </GlassBadge>
            <a
              href="https://github.com/Cenuon/omdb/releases/latest"
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1.5 text-xs font-medium text-neutral-600 transition-colors hover:text-neutral-950 dark:text-neutral-400 dark:hover:text-white"
            >
              <span>{c.hero.pillPrefix}</span>
              <HugeiconsIcon icon={ArrowUpRight01Icon} className="size-3.5 opacity-60" />
            </a>
          </div>

          <h1 className="mt-7 text-4xl font-semibold tracking-[-0.04em] leading-[1.06] text-neutral-950 sm:text-6xl dark:text-white">
            {c.hero.titleLine1}
            <br />
            <span className="text-neutral-500 dark:text-neutral-400">{c.hero.titleLine2}</span>
          </h1>

          <p className="mx-auto mt-5 max-w-2xl text-base leading-relaxed text-neutral-600 sm:text-lg dark:text-neutral-400">
            {c.hero.subtitle}
          </p>

          {/* Primary CTA Row — colorless crystal-clear Liquid Glass buttons over grid & rings */}
          <div className="mt-9 flex flex-wrap items-center justify-center gap-3">
            <GlassButton
              asChild
              size="lg"
              material="clear"
              tint={0.62}
              icon={<HugeiconsIcon icon={Download01Icon} />}
              iconPosition="start"
            >
              <a href="#download">{downloadLabelMap[detectedOS]}</a>
            </GlassButton>

            <GlassButton
              asChild
              size="lg"
              material="clear"
              tint={0.62}
              icon={<HugeiconsIcon icon={GithubIcon} />}
              iconPosition="start"
            >
              <a
                href="https://github.com/Cenuon/omdb"
                target="_blank"
                rel="noopener noreferrer"
              >
                {c.hero.github}
              </a>
            </GlassButton>
          </div>
        </div>

        {/* Non-glass Apple Keynote typographic stat strip over oversized RUST · GPUI · METAL background text */}
        <div className="relative isolate mx-auto mt-14 max-w-4xl py-7">
          <div
            aria-hidden
            className="pointer-events-none absolute inset-x-0 top-1/2 -z-10 flex -translate-y-1/2 items-center justify-center overflow-hidden select-none"
          >
            <div className="w-full py-2 text-center font-mono text-[44px] font-bold tracking-[0.22em] whitespace-nowrap text-black/[0.06] uppercase sm:text-[74px] dark:text-white/[0.07]">
              RUST · GPUI · METAL
            </div>
          </div>

          <div className="grid grid-cols-1 gap-8 text-center sm:grid-cols-3 sm:gap-0 sm:divide-x sm:divide-black/[0.08] dark:sm:divide-white/[0.1]">
            <div className="px-6 py-1">
              <div className="text-[11px] font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
                Metal GPU · 120Hz
              </div>
              <p className="mt-2.5 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-4xl dark:text-white">
                0 Electron
              </p>
              <p className="mt-1.5 text-xs text-neutral-600 dark:text-neutral-400">
                {c.hero.metric1Label}
              </p>
            </div>

            <div className="px-6 py-1">
              <div className="text-[11px] font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
                SQL · OLAP · KV · AI
              </div>
              <p className="mt-2.5 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 tabular-nums sm:text-4xl dark:text-white">
                104
              </p>
              <p className="mt-1.5 text-xs text-neutral-600 dark:text-neutral-400">
                {c.hero.metric2Label}
              </p>
            </div>

            <div className="px-6 py-1">
              <div className="text-[11px] font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
                stdio + HTTP · 4-Tier
              </div>
              <p className="mt-2.5 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-4xl dark:text-white">
                Built-in MCP
              </p>
              <p className="mt-1.5 text-xs text-neutral-600 dark:text-neutral-400">
                {c.hero.metric3Label}
              </p>
            </div>
          </div>
        </div>

        {/* Real Application Screenshot Stage — Authentic App PNGs + Single Top GlassTabs Switcher */}
        <div className="relative z-10 mx-auto mt-10 max-w-5xl">
          <div className="mb-5 flex justify-center py-1">
            <GlassTabs
              aria-label={isZh ? "应用主题截图切换" : "Application theme preview"}
              size="md"
              value={tabValue}
              onValueChange={(val) => onSelectShot(val)}
              options={tabOptions}
            />
          </div>

          <figure className="overflow-hidden rounded-[24px] border border-black/12 bg-[#0b0d13] shadow-[0_28px_70px_rgba(0,0,0,0.16)] dark:border-white/15 dark:shadow-[0_28px_70px_rgba(0,0,0,0.55)]">
            <a
              href={currentShot.src}
              target="_blank"
              rel="noopener noreferrer"
              className="block"
              title={isZh ? "点击查看原尺寸截图" : "Open full resolution screenshot"}
            >
              <img
                src={currentShot.src}
                alt={
                  isZh
                    ? `Omdb 原生桌面应用真实截图（${currentShot.zh}）`
                    : `Omdb native desktop screenshot (${currentShot.en})`
                }
                width={1440}
                height={900}
                className="block h-auto w-full object-cover"
              />
            </a>
            <figcaption className="flex flex-wrap items-center justify-between gap-2 border-t border-white/10 bg-neutral-950/92 px-5 py-3 text-xs text-neutral-300">
              <span className="font-semibold text-white">
                {isZh ? `${currentShot.zh} · ${currentShot.enShort}` : currentShot.en}
              </span>
              <span className="text-neutral-400">{c.hero.shotNote}</span>
            </figcaption>
          </figure>
        </div>
      </div>
    </section>
  );
}
