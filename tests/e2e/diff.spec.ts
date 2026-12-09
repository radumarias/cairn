// Diff mode (UX9): a real `cairn serve` of a temporary git copy of rust-notes
// with one committed change on a feature branch and one uncommitted edit. The
// diff marks the changed cards and the cards that depend on them.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const LEFTOVERS = new Set(["graphify-out", ".cairn", "target"]);

let scratch: string;
let child: ChildProcess;
let base: string;

const git = (repo: string, ...args: string[]) =>
  execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], {
    stdio: "pipe",
    env: Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("GIT_"))),
  });

test.beforeAll(async () => {
  // A real graphify extract can take a while on a cold runner.
  test.setTimeout(5 * 60_000);
  scratch = mkdtempSync(join(tmpdir(), "cairn-diff-"));
  const repo = join(scratch, "rust-notes");
  cpSync(join(root, "fixtures/repos/rust-notes"), repo, {
    recursive: true,
    filter: (src) => !LEFTOVERS.has(basename(src)),
  });
  git(repo, "init", "-q", "-b", "main");
  git(repo, "add", "-A");
  git(repo, "commit", "-q", "-m", "base");
  git(repo, "checkout", "-q", "-b", "feature");
  const file = join(repo, "src/validate.rs");
  writeFileSync(file, readFileSync(file, "utf8").replace("n == 0", "n < 1"));
  git(repo, "commit", "-q", "-am", "loosen the empty check");

  const env = { ...process.env };
  delete env.GRAPHIFY_OUT;
  child = spawn(process.env.CAIRN_BIN ?? join(root, "target/debug/cairn"), ["serve", repo, "--no-open", "--port", "0"], {
    env,
    stdio: ["ignore", "pipe", "ignore"],
  });
  base = await new Promise<string>((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("cairn serve printed no URL")), 5 * 60_000);
    createInterface({ input: child.stdout! }).on("line", (line) => {
      if (line.startsWith("http://")) {
        clearTimeout(timer);
        ok(line.trim());
      }
    });
    child.once("exit", () => fail(new Error("cairn serve exited early")));
  });
});

test.afterAll(async () => {
  child?.kill("SIGINT");
  rmSync(scratch, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

test("the Diff toggle marks the changed card and the cards that depend on it", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("cairn.welcome", "seen"));
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(base + "#/explore?in=file:src/validate.rs");

  const marked = page.locator("[data-card]").getByText("changed", { exact: true });
  await expect(page.locator("[data-card]").first()).toBeVisible();
  await expect(marked).toHaveCount(0);
  const toggle = page.getByRole("button", { name: /^Diff (off|on)$/ });
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");

  const panel = page.getByRole("region", { name: "Diff" });
  await expect(panel.getByRole("button", { name: /^function check_title\(\)/ })).toBeVisible();
  // The caller of the changed function is in the blast radius; the changed one is not listed there.
  await expect(panel.getByText("Affected", { exact: false }).first()).toBeVisible();
  await expect(panel.getByRole("button", { name: /\.save\(\)/ }).first()).toBeVisible();

  await expect(marked).toHaveCount(1);

  await toggle.click();
  await expect(panel).toHaveCount(0);
  await expect(marked).toHaveCount(0);
});

test("dark screenshot of diff mode", async ({ page }, info) => {
  await page.addInitScript(() => {
    localStorage.setItem("cairn.welcome", "seen");
    localStorage.setItem("cairn.theme", "dark");
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(base + "#/explore?in=file:src/validate.rs");
  await page.getByRole("button", { name: /^Diff off$/ }).click();
  await expect(page.getByRole("region", { name: "Diff" }).getByRole("button", { name: /^function check_title\(\)/ })).toBeVisible();
  await page.waitForTimeout(500);
  const out = process.env.CAIRN_SHOT_DIR;
  if (out) await page.screenshot({ path: join(out, "ux9-diff.png") });
  info.annotations.push({ type: "screenshot", description: out ? "written" : "skipped" });
});
