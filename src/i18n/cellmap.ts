// Dictionary: the cell around the robot in the workspace view — the belt, what the camera
// sees, the parts it found, the pick window and the trays.
// OWNER: ui-cellmap.
// Every key needs both languages; keep the same key order in `en` and `vi`.
import type { Dicts } from "./index";

export const cellmap: Dicts = {
  en: {
    "cellmap.toggle": "Cell",
    "cellmap.toggle.hint": "Show what is around the robot: the belt, what the camera sees, the parts it found and the trays",
    "cellmap.camera": "Camera: {jobs}",
    "cellmap.belt": "Belt",
    "cellmap.belt.speed": "Belt, {speed} mm/s",
    "cellmap.window": "Pick window",
    "cellmap.legend": "Dashed frame: what the camera sees.",
    "cellmap.legend.belt": "Dashed frame: what the camera sees. Grey band: the belt, the arrows show the way it runs.",
    "cellmap.note.riding": "“{list}”: {n} of {count} parts still on the belt, drawn where it has carried them.",
    "cellmap.note.seen": "“{list}”: {n} parts in the picture taken {when} ago.",
    "cellmap.note.list": "“{list}”: {n} parts.",
    "cellmap.note.noList": "No parts yet: they appear when a program takes a picture.",
    "cellmap.note.target": "Ring: the part the program last went for.",
    "cellmap.note.target.belt": "Ring: the part the program last went for, where the belt would have carried it by now.",
    "cellmap.note.missed": "Dashed ring: a part that got away before the robot reached it.",
    "cellmap.note.uncalibrated": "Not drawn, the camera is not calibrated yet: {jobs}.",
    "cellmap.note.cut": "Part of the cell lies outside this drawing.",
    "cellmap.age.s": "{n} s",
    "cellmap.age.min": "{n} min",
  },
  vi: {
    "cellmap.toggle": "Hệ thống",
    "cellmap.toggle.hint": "Hiện những gì quanh robot: băng tải, vùng camera nhìn, các vật camera tìm thấy và các khay",
    "cellmap.camera": "Camera: {jobs}",
    "cellmap.belt": "Băng tải",
    "cellmap.belt.speed": "Băng tải, {speed} mm/s",
    "cellmap.window": "Vùng gắp",
    "cellmap.legend": "Khung nét đứt: vùng camera nhìn.",
    "cellmap.legend.belt": "Khung nét đứt: vùng camera nhìn. Dải xám: băng tải, mũi tên chỉ chiều chạy.",
    "cellmap.note.riding": "“{list}”: {n} trong {count} vật còn trên băng tải, vẽ ở chỗ băng đã đưa chúng tới.",
    "cellmap.note.seen": "“{list}”: {n} vật trong ảnh chụp cách đây {when}.",
    "cellmap.note.list": "“{list}”: {n} vật.",
    "cellmap.note.noList": "Chưa có vật nào: chúng hiện ra khi chương trình chụp ảnh.",
    "cellmap.note.target": "Vòng tròn: vật chương trình vừa tới gắp.",
    "cellmap.note.target.belt": "Vòng tròn: vật chương trình vừa tới gắp, ở chỗ băng tải lẽ ra đã đưa nó tới lúc này.",
    "cellmap.note.missed": "Vòng nét đứt: vật đã trôi qua trước khi robot tới.",
    "cellmap.note.uncalibrated": "Chưa vẽ được vì camera chưa hiệu chuẩn: {jobs}.",
    "cellmap.note.cut": "Một phần hệ thống nằm ngoài hình vẽ này.",
    "cellmap.age.s": "{n} giây",
    "cellmap.age.min": "{n} phút",
  },
};
