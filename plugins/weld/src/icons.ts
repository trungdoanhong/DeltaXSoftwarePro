import left from "@tabler/icons/outline/layout-sidebar.svg?raw";
import right from "@tabler/icons/outline/layout-sidebar-right.svg?raw";
import edge from "@tabler/icons/outline/select.svg?raw";
import translate from "@tabler/icons/outline/arrows-move.svg?raw";
import rotate from "@tabler/icons/outline/rotate.svg?raw";
import tilt from "@tabler/icons/outline/angle.svg?raw";
import check from "@tabler/icons/outline/checks.svg?raw";
import play from "@tabler/icons/outline/player-play.svg?raw";
import pause from "@tabler/icons/outline/player-pause.svg?raw";
import follow from "@tabler/icons/outline/focus-2.svg?raw";
import replay from "@tabler/icons/outline/repeat.svg?raw";
import box from "@tabler/icons/outline/box.svg?raw";
import mark from "@tabler/icons/outline/plus.svg?raw";
import undo from "@tabler/icons/outline/arrow-back-up.svg?raw";
import settings from "@tabler/icons/outline/adjustments.svg?raw";
import refresh from "@tabler/icons/outline/refresh.svg?raw";
import pose from "@tabler/icons/outline/view-360.svg?raw";
const icons={left,right,edge,translate,rotate,tilt,check,play,pause,follow,replay,box,mark,undo,settings,refresh,pose};
export function icon(name:keyof typeof icons) {
  return icons[name].replace("<svg",'<svg aria-hidden="true"');
}
