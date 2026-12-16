import { useEffect, useState } from "react";

import { GlassToaster } from "@/components/liquid-glass/glass-toast";
import { CapabilitiesSection } from "@/components/CapabilitiesSection";
import { DownloadSection } from "@/components/DownloadSection";
import { Footer } from "@/components/Footer";
import { HeroSection } from "@/components/HeroSection";
import { Navbar } from "@/components/Navbar";
import { ShortcutsAndFaqSection } from "@/components/ShortcutsAndFaqSection";
import { SourcesSection } from "@/components/SourcesSection";
import {
  COPY,
  DEFAULT_VERSION,
  type ClientOS,
  type Lang,
  type ShotId,
  type SiteTheme,
} from "@/data/content";

function detectClientOS(): ClientOS {
  const ua = navigator.userAgent || "";
  const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
  const platform = nav.userAgentData?.platform || navigator.platform || "";
  const combined = `${ua} ${platform}`.toLowerCase();

  if (combined.includes("win")) return "windows-x64";
  if (combined.includes("linux") && !combined.includes("android")) return "linux-x64";
  if (combined.includes("mac")) return "macos-arm64";
  return "macos-arm64";
}

function getInitialLang(): Lang {
  try {
    const saved = localStorage.getItem("omdb_site_lang");
    if (saved === "en" || saved === "zh-CN") return saved;
  } catch {
    // ignore storage errors
  }
  return "zh-CN";
}

function getInitialTheme(): SiteTheme {
  try {
    const saved = localStorage.getItem("omdb_site_theme");
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    // ignore storage errors
  }
  return "light";
}

export function App() {
  const [lang, setLang] = useState<Lang>(getInitialLang);
  const [theme, setTheme] = useState<SiteTheme>(getInitialTheme);
  const [version, setVersion] = useState<string>(DEFAULT_VERSION);
  const [activeShot, setActiveShot] = useState<ShotId>(() =>
    getInitialTheme() === "dark" ? "theme-02" : "theme-05",
  );
  const [shotManuallySelected, setShotManuallySelected] = useState(false);
  const [detectedOS] = useState<ClientOS>(detectClientOS);

  useEffect(() => {
    document.documentElement.lang = lang;
    document.title = COPY[lang].docTitle;
    try {
      localStorage.setItem("omdb_site_lang", lang);
    } catch {
      // ignore storage errors
    }
  }, [lang]);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
    try {
      localStorage.setItem("omdb_site_theme", theme);
    } catch {
      // ignore storage errors
    }
    if (!shotManuallySelected) {
      setActiveShot(theme === "dark" ? "theme-02" : "theme-05");
    }
  }, [theme, shotManuallySelected]);

  useEffect(() => {
    const controller = new AbortController();
    fetch("https://api.github.com/repos/Cenuon/omdb/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
      signal: controller.signal,
    })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data && typeof data.tag_name === "string" && data.tag_name.startsWith("desktop-v")) {
          const ver = data.tag_name.slice("desktop-v".length).trim();
          if (/^\d+\.\d+\.\d+/.test(ver)) {
            setVersion(ver);
          }
        }
      })
      .catch(() => {
        // Keep default version when offline or rate-limited
      });
    return () => controller.abort();
  }, []);

  return (
    <div id="top" className="pattern min-h-screen">
      <Navbar
        lang={lang}
        theme={theme}
        onToggleLang={() => setLang((prev) => (prev === "zh-CN" ? "en" : "zh-CN"))}
        onToggleTheme={() => setTheme((prev) => (prev === "dark" ? "light" : "dark"))}
      />

      <main>
        <HeroSection
          lang={lang}
          version={version}
          detectedOS={detectedOS}
          activeShot={activeShot}
          onSelectShot={(id) => {
            setActiveShot(id);
            setShotManuallySelected(true);
          }}
        />
        <CapabilitiesSection lang={lang} />
        <SourcesSection lang={lang} />
        <ShortcutsAndFaqSection lang={lang} />
        <DownloadSection lang={lang} version={version} detectedOS={detectedOS} />
      </main>

      <Footer lang={lang} />

      <GlassToaster
        title={lang === "zh-CN" ? "通知" : "Notifications"}
        labels={
          lang === "zh-CN"
            ? { less: "收起", clear: "清空" }
            : { less: "Show less", clear: "Clear" }
        }
      />
    </div>
  );
}

export default App;
