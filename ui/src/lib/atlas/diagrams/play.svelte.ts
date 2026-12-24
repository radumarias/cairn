/** Steps on by itself until the last step. */
export class Play {
  on = $state(false);
  #timer: ReturnType<typeof setTimeout> | undefined;

  /**
   * To call while a component is being set up. `at`: the step that is shown,
   * `count`: how many there are, `go`: shows another one.
   */
  constructor(
    private readonly at: () => number,
    private readonly count: () => number,
    private readonly go: (step: number) => void,
    ms = 1500,
  ) {
    $effect(() => {
      if (!this.on) return;
      const next = this.at() + 1;
      if (next >= this.count()) {
        this.on = false;
        return;
      }
      this.#timer = setTimeout(() => this.go(next), ms);
      return () => clearTimeout(this.#timer);
    });
  }

  stop(): void {
    this.on = false;
  }

  toggle(): void {
    if (!this.on && this.at() >= this.count() - 1) this.go(0);
    this.on = !this.on;
  }
}
