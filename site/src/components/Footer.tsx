import { COPY, type Lang } from "@/data/content";

interface FooterProps {
  lang: Lang;
}

export function Footer({ lang }: FooterProps) {
  const c = COPY[lang];

  return (
    <footer className="py-10 text-xs text-neutral-500 dark:text-neutral-400">
      <div className="mx-auto flex max-w-6xl flex-col items-start justify-between gap-6 px-5 sm:flex-row sm:items-center">
        <div className="flex items-center gap-3">
          <img
            src="./assets/logo.png"
            alt="Omdb Logo"
            width={22}
            height={22}
            className="size-[22px] rounded-md object-contain"
          />
          <span className="font-semibold text-neutral-800 dark:text-neutral-200">
            Omdb · Oh My Database
          </span>
          <span className="rounded-full bg-black/[0.05] px-2.5 py-0.5 text-[11px] font-medium dark:bg-white/[0.08]">
            Apache-2.0
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-5 font-medium">
          <a
            href="https://github.com/Cenuon/omdb"
            target="_blank"
            rel="noopener noreferrer"
            className="hover:text-neutral-950 dark:hover:text-white"
          >
            GitHub
          </a>
          <a
            href="https://github.com/Cenuon/omdb/releases"
            target="_blank"
            rel="noopener noreferrer"
            className="hover:text-neutral-950 dark:hover:text-white"
          >
            Releases
          </a>
          <a
            href="https://github.com/Cenuon/omdb/blob/main/CHANGELOG.md"
            target="_blank"
            rel="noopener noreferrer"
            className="hover:text-neutral-950 dark:hover:text-white"
          >
            Changelog
          </a>
          <a
            href="https://github.com/Cenuon/omdb/issues"
            target="_blank"
            rel="noopener noreferrer"
            className="hover:text-neutral-950 dark:hover:text-white"
          >
            Issues
          </a>
          <a
            href="https://github.com/Cenuon/omdb/blob/main/crates/ARCHITECTURE.md"
            target="_blank"
            rel="noopener noreferrer"
            className="hover:text-neutral-950 dark:hover:text-white"
          >
            Architecture
          </a>
        </div>

        <p>
          {c.footer.ackPrefix}
          <a
            href="https://github.com/t8y2/dbx"
            target="_blank"
            rel="noopener noreferrer"
            className="font-medium text-neutral-800 underline decoration-neutral-400/70 underline-offset-4 transition-colors hover:text-neutral-950 dark:text-neutral-200 dark:hover:text-white"
          >
            t8y2/dbx
          </a>
          {c.footer.ackSuffix}
        </p>
      </div>
    </footer>
  );
}
