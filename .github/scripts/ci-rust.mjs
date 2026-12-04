import { spawnSync } from "node:child_process";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { rustGroups } from "./ci-config.mjs";

export function rustCommand(action, group, mode) {
  if (!["test", "doctest", "clippy", "tree"].includes(action) || !["full", "fast"].includes(mode) || (group !== "workspace" && !Object.hasOwn(rustGroups, group)) || (action === "clippy" && group !== "workspace")) {
    throw new Error(`Unknown Rust CI configuration: ${action}/${group}/${mode}`);
  }
  const capabilityFeatures = ["duckdb-sidecar", "dynamodb", "mq-admin", "sqlite-sqlcipher", "sqlserver-native-attention"];
  if (mode === "full") capabilityFeatures.push("system-fonts");
  const appFeatures = ["omdb", "omdb-core", "omdb-web"].flatMap((name) => capabilityFeatures.map((feature) => `${name}/${feature}`));
  const foundationFeatures = [
    "omdb-types/mq-admin",
    "omdb-types/openapi",
    "omdb-sql/duckdb-sidecar",
    "omdb-sql/openapi",
    "omdb-sql-data/openapi",
    "omdb-sql-schema/duckdb-sidecar",
    "omdb-platform/downloads",
    "omdb-platform/host-prompts",
    "omdb-platform/test-support",
    "omdb-plugin-runtime/default",
    "omdb-plugin-runtime/test-support",
  ];
  const features =
    group === "foundation"
      ? foundationFeatures
      : group === "drivers"
        ? [
            ...["duckdb-sidecar", "dynamodb", "mq-admin", "sqlite-bundled", "sqlite-sqlcipher", "sqlserver-native-attention", "test-support"].map((feature) => `omdb-drivers/${feature}`),
            "omdb-driver-agent/test-support",
            "omdb-driver-mysql/test-support",
            "omdb-driver-redis/test-support",
            "omdb-driver-support/test-support",
            "omdb-sqlite-worker/runtime",
            "omdb-types/openapi",
            "omdb-sql-data/openapi",
          ]
        : appFeatures;
  const packages = group === "workspace" ? ["--workspace"] : rustGroups[group].flatMap((name) => ["--package", name]);
  const command = action === "test" ? ["nextest", "run", "--no-fail-fast"] : action === "doctest" ? ["test", "--doc"] : [action];
  return [...command, ...packages, "--locked", ...(["test", "clippy"].includes(action) ? ["--timings"] : []), ...(action === "clippy" ? ["--all-targets"] : []), "--no-default-features", "--features", features.join(","), ...(action === "clippy" ? ["--", "-D", "warnings"] : [])];
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const args = rustCommand(...process.argv.slice(2, 5));
  console.log(`cargo ${args.join(" ")}`);
  const result = spawnSync("cargo", args, { stdio: "inherit" });
  if (result.error) throw result.error;
  process.exit(result.status ?? 1);
}
