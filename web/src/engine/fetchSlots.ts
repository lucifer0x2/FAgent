/**
 * Requests the worker runs at once, fonts and images together. A browser opens at most six
 * HTTP/1.1 connections per origin and the page's EventSource holds one; a request queued in
 * the browser would run its timeout (which starts with the fetch) while it waits.
 */
export const FETCHES_AT_ONCE = 5;

/** A request waiting for, or holding, a slot. */
export interface SlotTask<T> {
  promise: Promise<T>;
  /** A frame waits for it now: it takes the next free slot, before the lookahead's. */
  promote(): void;
  /** Nobody waits for it now (a superseded sync): queued, it waits behind urgent requests. */
  demote(): void;
  /** Rejects it with `cause` if it has not started; a running request is left to settle. */
  cancel(cause: Error): void;
}

type Waiter = { urgent: boolean; start: () => void };

/**
 * One pool of request slots shared by font and image loads. Urgent requests (what a frame
 * waits for) take the next free slot before lookahead ones, and lookahead holds at most
 * `FETCHES_AT_ONCE - 1` running slots, so one stays free for urgent work.
 */
export class FetchSlots {
  private queue: Waiter[] = [];
  private running = 0;
  private lookahead = 0;

  run<T>(task: () => Promise<T>, options: { urgent?: boolean } = {}): SlotTask<T> {
    let urgent = Boolean(options.urgent);
    let state: "queued" | "running" | "done" = "queued";
    let cancel: (cause: Error) => void = () => {};
    const waiter: Waiter = { urgent, start: () => {} };
    const promise = new Promise<T>((resolve, reject) => {
      cancel = reject;
      waiter.start = () => {
        state = "running";
        this.running++;
        const counted = !urgent;
        if (counted) this.lookahead++;
        let started: Promise<T>;
        try {
          started = task();
        } catch (cause) {
          started = Promise.reject(cause);
        }
        started.then(resolve, reject).finally(() => {
          state = "done";
          this.running--;
          // A promoted lookahead request already left the lookahead count.
          if (counted && !urgent) this.lookahead--;
          this.next();
        });
      };
    });
    this.queue.push(waiter);
    this.next();
    return {
      promise,
      promote: () => {
        if (urgent) return;
        urgent = waiter.urgent = true;
        if (state === "running") this.lookahead--;
        this.next();
      },
      demote: () => {
        // Running, it keeps its slot; promoted again if a newer load needs it.
        if (state === "queued") urgent = waiter.urgent = false;
      },
      cancel: (cause) => {
        if (state !== "queued") return;
        state = "done";
        this.queue.splice(this.queue.indexOf(waiter), 1);
        cancel(cause);
      },
    };
  }

  /** Requests holding a slot. */
  active() {
    return this.running;
  }

  private next() {
    while (this.running < FETCHES_AT_ONCE && this.queue.length) {
      let index = this.queue.findIndex((waiter) => waiter.urgent);
      if (index < 0) {
        if (this.lookahead >= FETCHES_AT_ONCE - 1) return;
        index = 0;
      }
      const [waiter] = this.queue.splice(index, 1);
      waiter.start();
    }
  }
}
