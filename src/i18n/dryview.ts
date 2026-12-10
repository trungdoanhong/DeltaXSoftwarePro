// Dictionary: a dry run played on the robot in the workspace view, and its timeline.
// OWNER: ui-dryview.
// Every key needs both languages; keep the same key order in `en` and `vi`.
import type { Dicts } from "./index";

export const dryview: Dicts = {
  en: {
    "dryview.open": "Play in 3D",
    "dryview.open.hint": "Play this dry run on the robot in the 3D view of the Workspace panel. Nothing is sent to the robot.",
    "dryview.label": "Dry run in 3D",
    "dryview.title": "Dry run: {name}",
    "dryview.nothingSent": "A dry run played back: nothing is sent to the robot.",
    "dryview.play": "Play",
    "dryview.pause": "Pause",
    "dryview.replay": "Play again",
    "dryview.scrub": "Time in the dry run",
    "dryview.time": "{now} / {total} s",
    "dryview.line": "Line {n}",
    "dryview.toolOn": "Tool on",
    "dryview.hit": "{time} s, line {line}: goes {depth} mm into {what}",
    "dryview.hit.noLine": "{time} s: goes {depth} mm into {what}",
    "dryview.hits": "{n} collisions so far",
    "dryview.hits.one": "{n} collision so far",
    "dryview.speed": "Playback speed",
    "dryview.close": "Close the dry run",
  },
  vi: {
    "dryview.open": "Xem chạy thử trong 3D",
    "dryview.open.hint": "Phát lần chạy thử này trên robot trong khung 3D của bảng Vùng làm việc. Không gửi gì tới robot.",
    "dryview.label": "Chạy thử trong 3D",
    "dryview.title": "Chạy thử: {name}",
    "dryview.nothingSent": "Đang phát lại lần chạy thử: không gửi gì tới robot.",
    "dryview.play": "Phát",
    "dryview.pause": "Tạm dừng",
    "dryview.replay": "Phát lại",
    "dryview.scrub": "Thời điểm trong lần chạy thử",
    "dryview.time": "{now} / {total} s",
    "dryview.line": "Dòng {n}",
    "dryview.toolOn": "Đang bật công cụ",
    "dryview.hit": "{time} s, dòng {line}: đi sâu {depth} mm vào {what}",
    "dryview.hit.noLine": "{time} s: đi sâu {depth} mm vào {what}",
    "dryview.hits": "Đã va chạm {n} lần",
    "dryview.hits.one": "Đã va chạm {n} lần",
    "dryview.speed": "Tốc độ phát",
    "dryview.close": "Đóng lần chạy thử",
  },
};
