/** Steps on by itself until the last step. */
export class Play {
  on = $state(false);
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** It begins anew, and the first step may not be there yet: an address changes later. */
  #anew = false;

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
        if (!this.#anew) this.on = false;
        return;
      }
      this.#anew = false;
      this.#timer = setTimeout(() => this.go(next), ms);
      return () => clearTimeout(this.#timer);
    });
  }

  stop(): void {
    this.#anew = false;
    this.on = false;
  }

  toggle(): void {
    this.#anew = !this.on && this.count() > 1 && this.at() >= this.count() - 1;
    if (this.#anew) this.go(0);
    this.on = !this.on;
  }
}
