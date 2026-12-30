// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Reads of the same thing can overlap, and an older one can end last. Only the
// one that began last counts.

export class NewestRead {
  private begun = 0;
  /** The reads up to this one are dropped. */
  private dropped = 0;
  private newest: Promise<boolean> = Promise.resolve(false);

  /** Starts `read` at once. It asks `isNewest` after each wait, and writes
   * nothing once that is false. The answer is whether what is shown now was read
   * well: a read that a newer one has overtaken gives the newer one's answer. A
   * dropped read answers no, and so does one that throws. */
  run(read: (isNewest: () => boolean) => Promise<boolean>): Promise<boolean> {
    const mine = ++this.begun;
    const isDropped = () => mine <= this.dropped;
    const answer = (ok: boolean): boolean | Promise<boolean> => {
      if (isDropped()) return false;
      return mine === this.begun ? ok : this.newest;
    };
    this.newest = read(() => mine === this.begun && !isDropped()).then(answer, () =>
      answer(false),
    );
    return this.newest;
  }

  /** What still runs is old, for example because the connection is gone. */
  drop(): void {
    this.dropped = this.begun;
  }
}
