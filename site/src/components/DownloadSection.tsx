import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowUpRight01Icon, Copy01Icon, Download01Icon } from "@hugeicons/core-free-icons";

import { GlassButton } from "@/components/liquid-glass/glass-button";
import { toast } from "@/components/liquid-glass/glass-toast";
import { COPY, type ClientOS, type Lang } from "@/data/content";

interface DownloadSectionProps {
  lang: Lang;
  version: string;
  detectedOS: ClientOS;
}

const BUILD_COMMAND = `git clone https://github.com/Cenuon/omdb.git
cd omdb
make dev`;

export function DownloadSection({ lang, version, detectedOS }: DownloadSectionProps) {
  const c = COPY[lang];
  const tag = `desktop-v${version}`;
  const baseUrl = `https://github.com/Cenuon/omdb/releases/download/${tag}`;

  const platforms: Array<{
    os: ClientOS;
    title: string;
    arch: string;
    note: string;
    links: Array<{ label: string; hint: string; href: string }>;
  }> = [
    {
      os: "macos-arm64",
      title: c.download.platforms["macos-arm64"].title,
      arch: c.download.platforms["macos-arm64"].arch,
      note: c.download.macNote,
      links: [
        {
          label: ".dmg",
          hint: c.download.installer,
          href: `${baseUrl}/Omdb-${version}-arm64.dmg`,
        },
        {
          label: ".zip",
          hint: c.download.archive,
          href: `${baseUrl}/Omdb-${version}-arm64-mac.zip`,
        },
      ],
    },
    {
      os: "macos-x64",
      title: c.download.platforms["macos-x64"].title,
      arch: c.download.platforms["macos-x64"].arch,
      note: c.download.macNote,
      links: [
        {
          label: ".dmg",
          hint: c.download.installer,
          href: `${baseUrl}/Omdb-${version}.dmg`,
        },
        {
          label: ".zip",
          hint: c.download.archive,
          href: `${baseUrl}/Omdb-${version}-mac.zip`,
        },
      ],
    },
    {
      os: "windows-x64",
      title: c.download.platforms["windows-x64"].title,
      arch: c.download.platforms["windows-x64"].arch,
      note: c.download.winNote,
      links: [
        {
          label: ".zip",
          hint: c.download.portable,
          href: `${baseUrl}/Omdb-${version}-windows-x64.zip`,
        },
      ],
    },
    {
      os: "linux-x64",
      title: c.download.platforms["linux-x64"].title,
      arch: c.download.platforms["linux-x64"].arch,
      note: c.download.linuxNote,
      links: [
        {
          label: ".deb",
          hint: "Debian / Ubuntu",
          href: `${baseUrl}/Omdb-${version}-linux-x64.deb`,
        },
        {
          label: ".tar.gz",
          hint: c.download.portable,
          href: `${baseUrl}/Omdb-${version}-linux-x64.tar.gz`,
        },
      ],
    },
  ];

  async function handleCopyBuildCommand() {
    try {
      await navigator.clipboard.writeText(BUILD_COMMAND);
      toast.success(c.download.copiedToast);
    } catch {
      toast.info(BUILD_COMMAND);
    }
  }

  return (
    <section
      id="download"
      className="relative w-full overflow-hidden py-20 sm:py-24"
    >
      <div className="relative z-10 mx-auto max-w-6xl px-5">
        <div className="mx-auto max-w-2xl text-center">
          <p className="text-xs font-semibold tracking-[0.14em] text-neutral-500 uppercase dark:text-neutral-400">
            {c.download.eyebrow}
          </p>
          <h2 className="mt-3 text-3xl font-semibold tracking-[-0.03em] text-neutral-950 sm:text-5xl dark:text-white">
            {c.download.title}
          </h2>
          <p className="mt-4 text-base leading-relaxed text-neutral-600 dark:text-neutral-400">
            {c.download.desc}
          </p>

          <div className="mt-6 flex flex-wrap items-center justify-center gap-3 text-xs font-semibold">
            <span className="rounded-full border border-black/10 bg-white px-3.5 py-1.5 text-neutral-800 dark:border-white/12 dark:bg-[#141418] dark:text-neutral-200">
              Latest Release: {tag}
            </span>
            <a
              href="https://github.com/Cenuon/omdb/blob/main/CHANGELOG.md"
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 rounded-full border border-black/10 bg-white px-3.5 py-1.5 text-neutral-800 transition-colors hover:border-black/25 dark:border-white/12 dark:bg-[#141418] dark:text-neutral-200 dark:hover:border-white/30"
            >
              <span>{c.download.changelog}</span>
              <HugeiconsIcon icon={ArrowUpRight01Icon} className="size-3.5" />
            </a>
          </div>
        </div>

        {/* 4 Clean Monochrome Platform Cards with colorless clear GlassButtons */}
        <div className="mt-10 grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {platforms.map((plat) => {
            const isDetected = plat.os === detectedOS;
            return (
              <article
                key={plat.os}
                className={`flex flex-col justify-between rounded-[24px] border bg-white p-5 shadow-xs transition-all dark:bg-[#141418] ${
                  isDetected
                    ? "border-neutral-900 ring-1 ring-neutral-900/15 dark:border-white/40 dark:ring-white/20"
                    : "border-black/[0.08] dark:border-white/[0.08]"
                }`}
              >
                <div>
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="text-base font-semibold tracking-[-0.01em] text-neutral-950 dark:text-white">
                      {plat.title}
                    </h3>
                    {isDetected && (
                      <span className="shrink-0 rounded-full bg-neutral-950 px-2.5 py-0.5 text-[11px] font-semibold text-white dark:bg-white dark:text-neutral-950">
                        {c.download.recommended}
                      </span>
                    )}
                  </div>
                  <p className="mt-1 text-xs font-medium text-neutral-500 dark:text-neutral-400">
                    {plat.arch}
                  </p>

                  <div className="mt-5 flex flex-wrap gap-2">
                    {plat.links.map((link) => (
                      <GlassButton
                        key={link.label}
                        asChild
                        size="md"
                        material="clear"
                        icon={<HugeiconsIcon icon={Download01Icon} />}
                        iconPosition="start"
                      >
                        <a href={link.href} target="_blank" rel="noopener noreferrer">
                          {link.label} · {link.hint}
                        </a>
                      </GlassButton>
                    ))}
                  </div>
                </div>

                <p className="mt-5 text-[11px] leading-relaxed text-neutral-500 dark:text-neutral-400">
                  {plat.note}
                </p>
              </article>
            );
          })}
        </div>

        {/* Build from source strip */}
        <div className="mt-6 rounded-[24px] border border-black/[0.08] bg-white p-6 text-neutral-950 shadow-xs dark:border-white/[0.08] dark:bg-[#141418] dark:text-white">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div>
              <h3 className="text-base font-semibold">{c.download.buildTitle}</h3>
              <p className="mt-1 text-sm text-neutral-600 dark:text-neutral-400">
                {c.download.buildDesc}
              </p>
            </div>
            <GlassButton
              size="md"
              material="clear"
              icon={<HugeiconsIcon icon={Copy01Icon} />}
              iconPosition="start"
              onClick={handleCopyBuildCommand}
            >
              {c.download.copy}
            </GlassButton>
          </div>
          <pre className="mt-4 overflow-x-auto rounded-2xl bg-[#0d1117] px-5 py-4 font-mono text-xs leading-relaxed text-neutral-100">
            <code>{BUILD_COMMAND}</code>
          </pre>
        </div>
      </div>
    </section>
  );
}
