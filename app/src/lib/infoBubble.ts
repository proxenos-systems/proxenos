// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// When the bubble of an (i) glyph (Info.svelte) opens and closes, and where
// it stands. Apart from the component so that the tests can drive it under
// Node, where there is no DOM.

/** The glyph's box, in window coordinates. */
export interface GlyphBox {
  left: number;
  top: number;
  bottom: number;
}

export interface Size {
  width: number;
  height: number;
}

/** Between the glyph and its bubble, and between the bubble and the window's
 * edge, in px. */
const GAP = 4;
const EDGE = 8;

/** Under the glyph; above it when there is no room below; inside the window as
 * long as the glyph is. By hand because CSS anchors need Safari 26 and the app runs on
 * macOS 14. */
export function placeBubble(glyph: GlyphBox, bubble: Size, view: Size): { left: number; top: number } {
  const left = Math.max(EDGE, Math.min(glyph.left, view.width - bubble.width - EDGE));
  const below = glyph.bottom + GAP;
  if (below + bubble.height + EDGE <= view.height) return { left, top: below };
  const above = glyph.top - GAP - bubble.height;
  if (above >= EDGE) return { left, top: above };
  return { left, top: Math.max(EDGE, view.height - bubble.height - EDGE) };
}

/** Wires a glyph to its bubble, a `popover="manual"` element. `onchange` hears
 * each opening and closing. Returns the function that takes the wiring off. */
export function infoBubble(
  glyph: HTMLElement,
  bubble: HTMLElement,
  onchange: (open: boolean) => void,
): () => void {
  const view = glyph.ownerDocument.defaultView!;
  let open = false;
  let frame = 0;

  const place = () => {
    const at = placeBubble(
      glyph.getBoundingClientRect(),
      { width: bubble.offsetWidth, height: bubble.offsetHeight },
      { width: view.innerWidth, height: view.innerHeight },
    );
    bubble.style.left = `${at.left}px`;
    bubble.style.top = `${at.top}px`;
  };

  // Scrolled out of sight, the glyph takes its bubble along. The observer also
  // sees what a scrolling pane or dialog cuts off, which its box does not tell.
  const sight = new view.IntersectionObserver((seen) => {
    if (!seen.at(-1)!.isIntersecting) hide();
  });

  // Once a frame while the bubble is open: a scroll, a new sentence or a line
  // that appears above can move the glyph or change the bubble's size, and no
  // one event tells of them all.
  const follow = () => {
    // Moved within a list, the glyph can lose the focus without a blur event.
    if (glyph.ownerDocument.activeElement !== glyph) return hide();
    place();
    frame = view.requestAnimationFrame(follow);
  };

  const show = () => {
    // A web view without popovers keeps the glyph's `title`, and only that.
    if (open || typeof bubble.showPopover !== "function") return;
    open = true;
    bubble.showPopover();
    place();
    frame = view.requestAnimationFrame(follow);
    sight.observe(glyph);
    onchange(true);
  };

  const hide = () => {
    if (!open) return;
    open = false;
    view.cancelAnimationFrame(frame);
    sight.disconnect();
    bubble.hidePopover();
    onchange(false);
  };

  const onkeydown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      // This Escape is the bubble's: the dialog around it stays open.
      e.preventDefault();
      e.stopPropagation();
      hide();
    } else if (e.key === "Enter" || e.key === " ") {
      // Also on a repeat: a held Space would scroll the pane.
      e.preventDefault();
      // A repeat may come from a key held on the button that opened a dialog,
      // whose first focus is this glyph.
      if (!e.repeat) show();
    }
  };

  // The key-up of Tab lands on the glyph that Tab reached. The focus event
  // would also come when a dialog opens and gives its first focus to a glyph,
  // and when the window comes back to the front. The Tab of a window switch may
  // end here too: then the sentence shows until Escape or until the focus leaves.
  const onkeyup = (e: KeyboardEvent) => {
    if (e.key === "Tab") show();
  };

  const onclick = (e: Event) => {
    // Some glyphs lie in a <label>: unprevented, the click goes on to the
    // label's control, flips it and takes the focus.
    e.preventDefault();
    show();
  };

  glyph.addEventListener("keydown", onkeydown);
  glyph.addEventListener("keyup", onkeyup);
  glyph.addEventListener("click", onclick);
  glyph.addEventListener("blur", hide);

  return () => {
    hide();
    glyph.removeEventListener("keydown", onkeydown);
    glyph.removeEventListener("keyup", onkeyup);
    glyph.removeEventListener("click", onclick);
    glyph.removeEventListener("blur", hide);
  };
}
