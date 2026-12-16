import { HugeiconsIcon } from "@hugeicons/react";
import { Download01Icon, Moon02Icon, Sun02Icon } from "@hugeicons/core-free-icons";

import { GlassButton } from "@/components/liquid-glass/glass-button";
import { GlassButtonGroup, GlassButtonGroupItem } from "@/components/liquid-glass/glass-button-group";
import { COPY, type Lang, type SiteTheme } from "@/data/content";

interface NavbarProps {
  lang: Lang;
  theme: SiteTheme;
  onToggleLang: () => void;
  onToggleTheme: () => void;
}

export function Navbar({ lang, theme, onToggleLang, onToggleTheme }: NavbarProps) {
  const c = COPY[lang];

  return (
    <header className="sticky top-0 z-40 border-b border-black/[0.07] bg-[#f8fafc]/90 dark:border-white/[0.08] dark:bg-[#09090b]/90">
      <div className="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-5">
        <a href="#top" className="flex shrink-0 items-center gap-2.5 text-neutral-950 dark:text-white">
          <img
            src="./assets/logo.png"
            alt="Omdb Logo"
            width={30}
            height={30}
            className="size-[30px] rounded-lg object-contain"
          />
          <span className="text-[17px] font-semibold tracking-[-0.02em]">Omdb</span>
          <span className="hidden text-xs font-medium text-neutral-500 sm:inline dark:text-neutral-400">
            Oh My Database
          </span>
        </a>

        <nav className="hidden items-center gap-7 text-[13px] font-medium text-neutral-600 md:flex dark:text-neutral-400" aria-label="Primary Navigation">
          <a href="#showcase" className="transition-colors hover:text-neutral-950 dark:hover:text-white">
            {c.nav.showcase}
          </a>
          <a href="#capabilities" className="transition-colors hover:text-neutral-950 dark:hover:text-white">
            {c.nav.capabilities}
          </a>
          <a href="#datasources" className="transition-colors hover:text-neutral-950 dark:hover:text-white">
            {c.nav.sources}
          </a>
          <a href="#shortcuts" className="transition-colors hover:text-neutral-950 dark:hover:text-white">
            {c.nav.shortcuts}
          </a>
          <a href="#download" className="transition-colors hover:text-neutral-950 dark:hover:text-white">
            {c.nav.download}
          </a>
        </nav>

        <div className="flex items-center gap-2.5">
          <GlassButtonGroup
            aria-label={lang === "zh-CN" ? "语言与外观切换" : "Language and theme controls"}
            size="md"
            material="clear"
          >
            <GlassButtonGroupItem
              onClick={onToggleLang}
              aria-label={lang === "zh-CN" ? "Switch to English" : "切换至中文"}
            >
              {lang === "zh-CN" ? "EN" : "中文"}
            </GlassButtonGroupItem>
            <GlassButtonGroupItem
              onClick={onToggleTheme}
              aria-label={theme === "dark" ? "Switch to Light Mode" : "Switch to Dark Mode"}
            >
              <HugeiconsIcon icon={theme === "dark" ? Sun02Icon : Moon02Icon} />
            </GlassButtonGroupItem>
          </GlassButtonGroup>

          <GlassButton
            asChild
            size="md"
            material="clear"
            icon={<HugeiconsIcon icon={Download01Icon} />}
            iconPosition="start"
          >
            <a href="#download">{c.nav.cta}</a>
          </GlassButton>
        </div>
      </div>
    </header>
  );
}
