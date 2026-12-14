import edge from "@tabler/icons/outline/select.svg?raw";
import translate from "@tabler/icons/outline/arrows-move.svg?raw";
import rotate from "@tabler/icons/outline/rotate.svg?raw";
import tilt from "@tabler/icons/outline/angle.svg?raw";
import check from "@tabler/icons/outline/checks.svg?raw";
import play from "@tabler/icons/outline/player-play.svg?raw";
import pause from "@tabler/icons/outline/player-pause.svg?raw";
import follow from "@tabler/icons/outline/focus-2.svg?raw";
import replay from "@tabler/icons/outline/repeat.svg?raw";
import mark from "@tabler/icons/outline/plus.svg?raw";
import undo from "@tabler/icons/outline/arrow-back-up.svg?raw";
import refresh from "@tabler/icons/outline/refresh.svg?raw";
import pose from "@tabler/icons/outline/view-360.svg?raw";
import up from "@tabler/icons/outline/arrow-up.svg?raw";
import down from "@tabler/icons/outline/arrow-down.svg?raw";
import swap from "@tabler/icons/outline/arrows-exchange.svg?raw";
import minus from "@tabler/icons/outline/minus.svg?raw";
import trash from "@tabler/icons/outline/trash.svg?raw";
const icons={up,down,swap,minus,trash,edge,translate,rotate,tilt,check,play,pause,follow,replay,mark,undo,refresh,pose};
export function icon(name:keyof typeof icons) {
  return icons[name].replace("<svg",'<svg aria-hidden="true"');
}
