// Dictionary: the robot drawn in 3D in the workspace view.
// OWNER: ui-robot3d.
// Every key needs both languages; keep the same key order in `en` and `vi`.
import type { Dicts } from "./index";

export const robot3d: Dicts = {
  en: {
    "robot3d.toggle": "3D",
    "robot3d.toggle.hint": "See the robot in 3D, posed where it is now",
    "robot3d.label": "The robot in 3D",
    "robot3d.loading": "Loading the model…",
    "robot3d.noModel": "There is no 3D model of the {model} yet.",
    "robot3d.noWebgl": "This window cannot draw in 3D (WebGL is not available).",
    "robot3d.failed": "The model could not be loaded: {error}",
    "robot3d.unknown": "Position unknown: the robot is drawn in a resting pose.",
    "robot3d.outside": "The arms cannot reach this position: the robot is drawn where it last could be.",
    "robot3d.help": "Drag to turn, right-drag or Shift-drag to move, wheel to zoom, double-click to look from the front again.",
    "robot3d.legend": "Frame: the reach. Dot: the tool.",
    "robot3d.reset": "Front view",
    "robot3d.edit.help": "Drag a taught point or a box to move it (Shift: 10 mm steps). It is saved when you let go.",
    "robot3d.drag.at": "{name}: X {x} Y {y}",
    "robot3d.drag.outside": "outside the reach: it will not be moved",
  },
  vi: {
    "robot3d.toggle": "3D",
    "robot3d.toggle.hint": "Xem robot dạng 3D, đúng tư thế hiện tại",
    "robot3d.label": "Robot dạng 3D",
    "robot3d.loading": "Đang tải mô hình…",
    "robot3d.noModel": "Chưa có mô hình 3D của {model}.",
    "robot3d.noWebgl": "Cửa sổ này không vẽ được 3D (không có WebGL).",
    "robot3d.failed": "Không tải được mô hình: {error}",
    "robot3d.unknown": "Chưa biết vị trí: robot được vẽ ở tư thế nghỉ.",
    "robot3d.outside": "Tay robot không với tới vị trí này: robot được vẽ ở vị trí cuối cùng với tới được.",
    "robot3d.help": "Kéo để xoay, kéo chuột phải hoặc Shift-kéo để dời, lăn chuột để phóng to, nhấp đúp để nhìn lại từ phía trước.",
    "robot3d.legend": "Khung: vùng với tới. Chấm: đầu công cụ.",
    "robot3d.reset": "Nhìn từ trước",
    "robot3d.edit.help": "Kéo một điểm đã dạy hoặc một hộp để dời nó (giữ Shift: mỗi bước 10 mm). Thả chuột là lưu.",
    "robot3d.drag.at": "{name}: X {x} Y {y}",
    "robot3d.drag.outside": "nằm ngoài vùng với tới: sẽ không dời",
  },
};
