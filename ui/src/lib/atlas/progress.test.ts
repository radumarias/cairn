import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import started from "../../../../fixtures/api/getTrailProgress.started.json";
import type { Schemas } from "../../api/client";
import { Progress, type ProgressApi } from "./progress.svelte";

const kept = started as Schemas["TrailProgress"];

describe("Progress", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  const api = () => ({ load: vi.fn(async () => structuredClone(kept)), save: vi.fn<ProgressApi["save"]>(async () => ({})) });

  it("comes back as it was sent", async () => {
    const p = new Progress(api());
    await p.load();
    expect(p.snapshot()).toEqual(kept);
  });

  it("sends the whole of it once, a moment after the last change", async () => {
    const a = api();
    const p = new Progress(a);
    await p.load();
    p.markRead("one");
    p.answered("two", false);
    p.answered("two", true);
    p.markRead("one");
    expect(a.save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(400);
    expect(a.save).toHaveBeenCalledTimes(1);
    const sent = a.save.mock.calls[0]![0];
    expect(sent.read).toEqual(expect.arrayContaining(["one", "two"]));
    expect(sent.answers).toContainEqual({ stop: "two", right: true, first_try: false, tries: 2 });
    await p.flush();
    expect(a.save).toHaveBeenCalledTimes(1);
  });

  it("sends what is waiting when the page goes away", async () => {
    const a = api();
    const p = new Progress(a);
    await p.load();
    p.setNote("start", "In my words");
    p.setPoints("start", [0, 2]);
    await p.flush(true);
    expect(a.save).toHaveBeenCalledWith(expect.objectContaining({ notes: expect.arrayContaining([{ chapter: "start", text: "In my words", points: [0, 2] }]) }), true);
  });

  it("sends one save after the other, and the last one at once", async () => {
    const a = api();
    const done: (() => void)[] = [];
    a.save.mockImplementation(() => new Promise((ok) => done.push(() => ok({}))));
    const p = new Progress(a);
    await p.load();
    const read = () => a.save.mock.calls.map(([sent]) => sent.read.filter((id) => !kept.read.includes(id)).join(" "));
    for (const id of ["one", "two", "three"]) {
      p.markRead(id);
      await vi.advanceTimersByTimeAsync(400);
    }
    // The first is on its way, and an older one could not be told from a newer one there.
    expect(read()).toEqual(["one"]);
    done.shift()!();
    await vi.advanceTimersByTimeAsync(0);
    expect(read()).toEqual(["one", "one two three"]);

    p.markRead("four");
    void p.flush();
    expect(a.save).toHaveBeenCalledTimes(2);
    // The page goes away, and what waits with it.
    void p.flush(true);
    expect(read().at(-1)).toBe("one two three four");
    expect(a.save).toHaveBeenLastCalledWith(expect.anything(), true);
  });

  it("never saves over progress it could not read", async () => {
    const a = api();
    a.load.mockRejectedValueOnce(new Error("no server"));
    const p = new Progress(a);
    await p.load();
    expect(p.error).toContain("no server");
    p.markRead("one");
    await vi.advanceTimersByTimeAsync(1000);
    expect(a.save).not.toHaveBeenCalled();
    await p.retry();
    expect(p.error).toBeNull();
    expect(p.loaded).toBe(true);
    // Both what was kept and what was done meanwhile.
    expect(p.snapshot()).toEqual({ ...kept, read: [...kept.read, "one"] });
    await vi.advanceTimersByTimeAsync(400);
    expect(a.save).toHaveBeenLastCalledWith(p.snapshot(), false);
  });

  it("adds what was answered and written before it was loaded to what is kept", async () => {
    const a = api();
    const p = new Progress(a);
    const loading = p.load();
    const { stop, first_try, tries } = kept.answers[0]!;
    p.answered(stop, true);
    p.setNote("new", "In my words");
    p.setLast("here");
    await loading;
    expect(p.answers.get(stop)).toEqual({ right: true, firstTry: first_try, tries: tries + 1 });
    expect(p.notes.size).toBe(kept.notes.length + 1);
    expect([p.last, p.depth, p.route]).toEqual(["here", kept.depth, kept.route]);
  });

  it("takes over what another tab saved, and not over a change of its own", async () => {
    const a = api();
    const p = new Progress(a);
    await p.refresh();
    expect(a.load).not.toHaveBeenCalled();
    await p.load();
    const theirs = { ...structuredClone(kept), read: [...kept.read, "theirs"] };
    a.load.mockResolvedValue(theirs);
    await p.refresh();
    expect(p.snapshot()).toEqual(theirs);

    // Something is waiting to be saved.
    p.markRead("mine");
    await p.refresh();
    expect(a.load).toHaveBeenCalledTimes(2);
    expect(p.read.has("mine")).toBe(true);
    await p.flush();

    // Something is changed while the answer is on its way.
    const looking = p.refresh();
    p.markRead("later");
    await looking;
    expect([...p.read]).toEqual(expect.arrayContaining(["theirs", "mine", "later"]));
  });

  it("keeps what could not be saved when it looks again", async () => {
    const a = api();
    a.save.mockRejectedValueOnce(new Error("disk full"));
    const p = new Progress(a);
    await p.load();
    p.markRead("one");
    await p.flush();
    await p.refresh();
    expect(p.read.has("one")).toBe(true);
    expect(p.error).toContain("disk full");
  });

  it("says that a change was not saved, and tries again when asked", async () => {
    const a = api();
    a.save.mockRejectedValueOnce(new Error("disk full"));
    const p = new Progress(a);
    await p.load();
    p.setDepth("deep");
    await vi.advanceTimersByTimeAsync(400);
    expect(p.error).toContain("disk full");
    await p.retry();
    expect(p.error).toBeNull();
    expect(a.save).toHaveBeenLastCalledWith(expect.objectContaining({ depth: "deep" }), false);
  });

  it("forgets what was done and keeps the settings", async () => {
    const p = new Progress(api());
    await p.load();
    p.setDepth("overview");
    p.setRoute("quick");
    p.forget();
    expect(p.snapshot()).toEqual({ read: [], answers: [], notes: [], last: null, route: "quick", depth: "overview" });
  });
});
