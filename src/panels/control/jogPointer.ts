// Pointer input shared by axis and joint buttons. OWNER: ui-core.
import type { JogTarget } from "./jog";
import type { JogControls } from "./useJog";

export type JogPointer = Pick<PointerEvent, "pointerId" | "pointerType">;

type ButtonEvent = JogPointer & Pick<PointerEvent, "isPrimary" | "button" | "clientX" | "clientY" | "preventDefault"> & {
  currentTarget: {
    setPointerCapture(id: number): void;
    getBoundingClientRect(): Pick<DOMRect, "left" | "top" | "right" | "bottom">;
  };
};

// Touch capture keeps delivering events to the button even outside its bounds.
function outside(e: ButtonEvent) {
  const { left, top, right, bottom } = e.currentTarget.getBoundingClientRect();
  return e.clientX < left || e.clientX >= right || e.clientY < top || e.clientY >= bottom;
}

export function jogPointerHandlers(
  jog: Pick<JogControls, "down" | "up" | "cancel" | "pointerGone">,
  target: JogTarget,
  pointer: { current: JogPointer | null },
) {
  function abandon() {
    pointer.current = null;
    jog.pointerGone();
  }
  function lost(e: JogPointer) {
    if (pointer.current?.pointerId === e.pointerId) abandon();
  }
  return {
    onPointerDown(e: ButtonEvent) {
      if (e.button !== 0) return;
      if (!e.isPrimary) return abandon();
      if (e.pointerType === "touch") {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
      }
      pointer.current = { pointerId: e.pointerId, pointerType: e.pointerType };
      jog.down(target, "pointer");
    },
    onPointerMove(e: ButtonEvent) {
      if (e.pointerType === "touch" && pointer.current?.pointerId === e.pointerId && outside(e)) abandon();
    },
    onPointerUp(e: ButtonEvent) {
      if (e.button !== 0 || pointer.current?.pointerId !== e.pointerId) return;
      if (outside(e)) return abandon();
      pointer.current = null;
      jog.up();
    },
    onPointerLeave: lost,
    onPointerCancel: lost,
    onLostPointerCapture: lost,
    onContextMenu(e: Pick<Event, "preventDefault">) {
      e.preventDefault();
      // Mobile browsers request a menu while the finger is still down.
      if (pointer.current?.pointerType !== "touch") jog.cancel();
    },
  };
}
