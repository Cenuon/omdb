import { HugeiconsIcon } from "@hugeicons/react";
import { Download01Icon, Moon02Icon, Sun02Icon } from "@hugeicons/core-free-icons";

import { GlassButton } from "@/components/liquid-glass/glass-button";
import {
  GlassButtonGroup,
  GlassButtonGroupItem,
} from "@/components/liquid-glass/glass-button-group";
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
    <header className="pointer-events-none sticky top-0 z-40 pt-3 pb-1">
      <div className="mx-auto flex h-12 max-w-6xl items-center justify-between gap-3 px-5">
        {/* Left Brand Glass Island */}
        <GlassButton
          asChild
          size="md"
          material="clear"
          tint={0.42}
          className="pointer-events-auto gap-2 px-3.5"
        >
          <a href="#top" aria-label="Omdb Home">
            <img
              src="./assets/logo.png"
              alt="Omdb Logo"
              width={20}
              height={20}
              className="size-5 rounded-md object-contain"
            />
            <span className="text-[15px] font-semibold tracking-[-0.02em]">
              Omdb
            </span>
            <span className="hidden text-xs font-medium opacity-60 lg:inline">
              Oh My Database
            </span>
          </a>
        </GlassButton>

        {/* Center Primary Navigation Glass Pill */}
        <GlassButtonGroup
          aria-label="Primary Navigation"
          size="md"
          material="clear"
          tint={0.42}
          className="pointer-events-auto hidden md:inline-flex"
        >
          <GlassButtonGroupItem asChild>
            <a href="#showcase">{c.nav.showcase}</a>
          </GlassButtonGroupItem>
          <GlassButtonGroupItem asChild>
            <a href="#capabilities">{c.nav.capabilities}</a>
          </GlassButtonGroupItem>
          <GlassButtonGroupItem asChild>
            <a href="#datasources">{c.nav.sources}</a>
          </GlassButtonGroupItem>
          <GlassButtonGroupItem asChild>
            <a href="#faq">{c.nav.shortcuts}</a>
          </GlassButtonGroupItem>
          <GlassButtonGroupItem asChild>
            <a href="#download">{c.nav.download}</a>
          </GlassButtonGroupItem>
        </GlassButtonGroup>

        {/* Right Utility & Download Glass Islands (>= 8px gap) */}
        <div className="pointer-events-auto flex items-center gap-2.5">
          <GlassButtonGroup
            aria-label={
              lang === "zh-CN" ? "语言与外观切换" : "Language and theme controls"
            }
            size="md"
            material="clear"
            tint={0.42}
          >
            <GlassButtonGroupItem
              onClick={onToggleLang}
              aria-label={lang === "zh-CN" ? "Switch to English" : "切换至中文"}
            >
              {lang === "zh-CN" ? "EN" : "中文"}
            </GlassButtonGroupItem>
            <GlassButtonGroupItem
              onClick={onToggleTheme}
              aria-label={
                theme === "dark" ? "Switch to Light Mode" : "Switch to Dark Mode"
              }
            >
              <HugeiconsIcon icon={theme === "dark" ? Sun02Icon : Moon02Icon} />
            </GlassButtonGroupItem>
          </GlassButtonGroup>

          <GlassButton
            asChild
            size="md"
            material="clear"
            tint={0.42}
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
