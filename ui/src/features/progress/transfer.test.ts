import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import exported from "../../../../fixtures/api/exportProgress.json";
import wrongAnswers from "../../../../fixtures/api/exportProgress.wrong-answers.json";
import importRequest from "../../../../fixtures/api/importProgress.request.json";
import importResult from "../../../../fixtures/api/importProgress.json";
import paths from "../../../../fixtures/api/listPaths.json";
import report from "../../../../fixtures/api/getProgress.json";
import { ApiError } from "../../api/client";
import ExportDialog from "./ExportDialog.svelte";
import ImportDialog from "./ImportDialog.svelte";
import type { ProgressData } from "./model";
import { staleSteps } from "./model";
import { downloadFile, exportFileName, previewImport, type ProgressExport } from "./transfer";

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("export", () => {
  const build = vi.fn(async (o: { learner: string; wrong_answers: boolean }) =>
    ({ ...(o.wrong_answers ? wrongAnswers : exported), learner: o.learner }) as ProgressExport,
  );

  it("shows the exact file, the counts and the promise, and saves the same bytes", async () => {
    const save = vi.fn();
    localStorage.setItem("cairn.progress.name", "Ana");
    render(ExportDialog, { onclose: () => {}, build, save });
    const pre = await screen.findByLabelText("The file that will be saved");
    expect(build).toHaveBeenLastCalledWith({ learner: "Ana", wrong_answers: false });
    expect(screen.getByText(/4 records: 2 read, 1 passed, 1 stale/)).toBeTruthy();
    expect(screen.getByText("This is everything in the file.")).toBeTruthy();
    expect((screen.getByLabelText("Include wrong answers") as HTMLInputElement).checked).toBe(false);
    const shown = pre.textContent;
    expect(JSON.parse(shown ?? "")).toEqual({ ...exported, learner: "Ana" });

    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(save).toHaveBeenCalledWith("cairn-progress-ana.json", shown);
  });

  it("asks again with wrong answers when the box is ticked, and remembers the name", async () => {
    const save = vi.fn();
    render(ExportDialog, { onclose: () => {}, build, save });
    await screen.findByLabelText("The file that will be saved");
    await fireEvent.input(screen.getByLabelText(/Your name/), { target: { value: "Bo Li" } });
    await fireEvent.click(screen.getByLabelText("Include wrong answers"));
    await waitFor(() => expect(build).toHaveBeenLastCalledWith({ learner: "Bo Li", wrong_answers: true }));
    await waitFor(() => expect(screen.getByLabelText("The file that will be saved").textContent).toContain('"failed"'));
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(save).toHaveBeenCalledWith("cairn-progress-bo-li.json", expect.any(String));
    expect(localStorage.getItem("cairn.progress.name")).toBe("Bo Li");
  });

  it("downloads a Blob of the text without posting anything", async () => {
    let blob: Blob | null = null;
    vi.stubGlobal("URL", { createObjectURL: (b: Blob) => ((blob = b), "blob:x"), revokeObjectURL: () => {} });
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    downloadFile("cairn-progress-ana.json", '{"a":1}');
    expect(click).toHaveBeenCalled();
    expect(await (blob as unknown as Blob).text()).toBe('{"a":1}');
    vi.unstubAllGlobals();
  });

  it("closes on Escape from anywhere and not on a drag that ends on the backdrop", async () => {
    const onclose = vi.fn();
    render(ExportDialog, { onclose, build, save: vi.fn() });
    const sheet = await screen.findByRole("dialog");
    const backdrop = sheet.parentElement!;
    await fireEvent.mouseDown(sheet);
    await fireEvent.click(backdrop);
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("makes safe file names", () => {
    expect(exportFileName("Ana")).toBe("cairn-progress-ana.json");
    expect(exportFileName("../a/b")).toBe("cairn-progress-a-b.json");
    expect(exportFileName("  ")).toBe("cairn-progress.json");
  });
});

const fileOf = (text: string) => new File([text], "p.json", { type: "application/json" });
const choose = async (f: File) => {
  const input = screen.getByLabelText("A progress file") as HTMLInputElement;
  await fireEvent.change(input, { target: { files: [f] } });
};

describe("import", () => {
  it("previews the file, posts nothing until confirmed, then shows the counts", async () => {
    const send = vi.fn(async () => importResult);
    render(ImportDialog, { onclose: () => {}, send });
    await choose(fileOf(JSON.stringify(importRequest)));
    await screen.findByText("Ana");
    expect(screen.getByText("2026-12-04")).toBeTruthy();
    expect(screen.getByText("5")).toBeTruthy();
    expect(screen.getByText(/adds to your own progress and cannot be undone/)).toBeTruthy();
    expect(send).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await screen.findByText("Added 1, updated 1, kept 2, unknown 1.");
    expect(send).toHaveBeenCalledWith(importRequest);
  });

  it("shows the server's message on a 400 and keeps the file", async () => {
    const send = vi.fn(async () => {
      throw new ApiError(400, "invalid_request", "schema_version 9 is not known");
    });
    render(ImportDialog, { onclose: () => {}, send });
    await choose(fileOf(JSON.stringify(importRequest)));
    await fireEvent.click(await screen.findByRole("button", { name: "Import" }));
    await screen.findByText("schema_version 9 is not known");
  });

  it("refuses what is not a progress file without posting", async () => {
    const send = vi.fn();
    render(ImportDialog, { onclose: () => {}, send });
    await choose(fileOf("not json"));
    await screen.findByText(/not JSON/);
    expect((screen.getByRole("button", { name: "Import" }) as HTMLButtonElement).disabled).toBe(true);
    expect(() => previewImport("{}", 2)).toThrow(/no list of records/);
    expect(() => previewImport("{}", 5 * 1024 * 1024)).toThrow(/4 MiB/);
  });
});

describe("stale lessons", () => {
  it("lists a step that stands in a plan and in a generated path once", () => {
    const plan = {
      id: "plan:onboarding",
      title: "Onboarding",
      kind: "plan",
      problems: [],
      steps: [paths.paths[1]!.steps[1]],
    };
    const d = { report, paths: { paths: [plan, ...paths.paths] } } as unknown as ProgressData;
    const s = staleSteps(d);
    expect(s.map((x) => x.stepId)).toEqual(["follow-request/2"]);
    expect(s[0]?.pathId).toBe("plan:onboarding");
  });
});
