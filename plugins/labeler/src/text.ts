// The page's words in English and Vietnamese, the same keys in the same order.

const en = {
  job: "Camera of the vision job",
  "job.none": "The project has no vision job yet: add one in Vision, with a camera.",
  shoot: "Take a picture",
  "shoot.hint": "The job's search area as its camera sees it now. Move or change the parts between pictures: 30 to 100 pictures teach a model well.",
  classes: "Parts to name",
  "class.add": "Add",
  "class.new": "New part name",
  "class.remove": "Remove {name} and its boxes",
  pictures: "Pictures ({n})",
  "pictures.none": "No picture yet.",
  boxes: "{n} boxes",
  "picture.remove": "Remove this picture",
  draw: "Drag on the picture to box a {name}. Click a box to select it; Delete removes it.",
  "draw.none": "Take a picture to start.",
  dataset: "Dataset",
  "dataset.counts": "{pictures} pictures with boxes · {boxes} boxes",
  export: "Export the dataset…",
  "export.done": "Exported {n} files.",
  train: "Training computer",
  "train.hint": "Run trainer/trainer.py on the computer that trains (with Ultralytics). This plugin reaches it at {address}.",
  "train.epochs": "Rounds (epochs)",
  "train.send": "Send and train",
  "train.sending": "Sending {i} of {n}…",
  "train.status": "Training: {status}",
  "train.done": "Trained. The model is in this plugin's folder (models/best.pt).",
  "train.save": "Save the model…",
  "train.saved": "Saved {name}. Use it with the Delta X YOLO Finder plugin, or a YOLO detector in Vision.",
  "train.unreachable": "No trainer answers at {address}: start trainer/trainer.py there.",
  saved: "Saved.",
};

const vi: typeof en = {
  job: "Camera của job vision",
  "job.none": "Dự án chưa có job vision nào: thêm một job có camera trong Vision.",
  shoot: "Chụp ảnh",
  "shoot.hint": "Vùng tìm của job như camera đang thấy. Di chuyển hoặc đổi sản phẩm giữa các lần chụp: 30 đến 100 ảnh là đủ để dạy một mô hình tốt.",
  classes: "Các loại sản phẩm",
  "class.add": "Thêm",
  "class.new": "Tên loại mới",
  "class.remove": "Xoá {name} và các khung của nó",
  pictures: "Ảnh ({n})",
  "pictures.none": "Chưa có ảnh nào.",
  boxes: "{n} khung",
  "picture.remove": "Xoá ảnh này",
  draw: "Kéo trên ảnh để khoanh một {name}. Bấm vào khung để chọn; phím Delete để xoá.",
  "draw.none": "Chụp một ảnh để bắt đầu.",
  dataset: "Bộ dữ liệu",
  "dataset.counts": "{pictures} ảnh có khung · {boxes} khung",
  export: "Xuất bộ dữ liệu…",
  "export.done": "Đã xuất {n} file.",
  train: "Máy huấn luyện",
  "train.hint": "Chạy trainer/trainer.py trên máy huấn luyện (có Ultralytics). Plugin này gọi nó ở {address}.",
  "train.epochs": "Số vòng (epochs)",
  "train.send": "Gửi và huấn luyện",
  "train.sending": "Đang gửi {i} trên {n}…",
  "train.status": "Đang huấn luyện: {status}",
  "train.done": "Đã huấn luyện xong. Mô hình nằm trong thư mục của plugin (models/best.pt).",
  "train.save": "Lưu mô hình…",
  "train.saved": "Đã lưu {name}. Dùng nó với plugin Delta X YOLO Finder, hoặc một đầu dò YOLO trong Vision.",
  "train.unreachable": "Không có máy huấn luyện trả lời ở {address}: hãy chạy trainer/trainer.py ở đó.",
  saved: "Đã lưu.",
};

export type Key = keyof typeof en;
export type Lang = "en" | "vi";
const words = { en, vi };

export function text(lang: string, key: Key, vars?: Record<string, string | number>): string {
  let out: string = (words[lang as Lang] ?? en)[key];
  for (const [name, value] of Object.entries(vars ?? {})) out = out.split(`{${name}}`).join(String(value));
  return out;
}
