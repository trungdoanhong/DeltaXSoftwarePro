# Thiết kế: Đầu dò bên ngoài cho Vision

Trạng thái: **đã làm xong** (2026-12-06). Bản đầu nói DXV1 (giao thức TCP của phần mềm cũ);
cùng ngày đổi sang **Delta X Detector API** qua HTTP (mục 2, mục 12). Dữ liệu, `detect()` dùng
đầu dò, giao diện bước Parts, app tự chạy đầu dò sau khi người vận hành cho phép, tạo đầu dò
mẫu, thư viện Python, tài liệu, test (mục 11).

## 1. Mục tiêu

Cho phép một chương trình nhận dạng chạy ngoài app (Python + YOLO, OpenCV, C#, C++, PLC…)
tìm vật trên ảnh camera của app, còn **mọi phần còn lại vẫn do app làm như với vật tìm theo
màu**: hiệu chuẩn sang toạ độ robot, thứ tự gắp, "At most", băng tải (thời điểm chụp,
encoder, mỗi vật liệt kê một lần), bảng theo dõi dùng chung, và `#VisionLists` /
`#VisionItems` cho `detect()` / `readDetection()` / `captureAndDetect`.

Không làm trong bản này: chạy AI bên trong app, module WASM, HTTPS / mật khẩu cho đầu dò trên
máy khác (xem mục 9).

## 2. Vì sao HTTP, không giữ DXV1

Bản đầu giữ đúng DXV1 của phần mềm cũ (app là TCP server cổng 8844, đầu dò kết nối vào,
khung `DXV1 <số byte>\n<JSON>`, ảnh base64) để script cũ chạy không phải sửa. Dùng thử thì
thấy:

- Cổng cố định 8844 đụng với phần mềm cũ đang mở trên cùng máy (đã gặp thật).
- Người viết đầu dò phải tự lo bắt tay, đóng khung, đọc đúng số byte, nối lại khi app khởi
  động lại, chép `frameId` / `requestId`: khó cho người chỉ biết Python cơ bản, càng khó với
  C#, Node, PLC.
- Đầu dò trên máy khác (máy có GPU) phải kết nối ngược vào app.

Người dùng chốt không cần giữ DXV1. Với HTTP thì **đầu dò là server**, app là client:
mọi ngôn ngữ đều có sẵn web server, thử bằng `curl` hay trình duyệt được, đầu dò ở máy khác
chỉ là một địa chỉ, ảnh gửi nguyên JPEG (không base64), mỗi job một đầu dò một cổng, không
cần bắt tay hay mã ảnh (mỗi yêu cầu có câu trả lời của riêng nó).

## 3. Luồng dữ liệu

```
Camera ─▶ app chụp ─▶ cắt theo vùng (Region) ─▶ JPEG ─▶ POST /detect ─▶ đầu dò
                                                                       │ suy luận
app ◀── {"objects": [...]} (pixel trong ảnh đã gửi, loại vật, hộp, độ tin cậy) ◀┘
 │
 ├─ đổi pixel ảnh gửi → pixel ảnh gốc (cộng lại vùng cắt, tỉ lệ)
 ├─ ghép loại vật của đầu dò → Part (Type) của job; bỏ loại không có trong job
 ├─ lọc độ tin cậy, vật chạm mép vùng → "unclear"
 ├─ hiệu chuẩn → X, Y (mm), góc robot, kích thước mm
 └─ thứ tự gắp, At most, băng tải, bảng theo dõi → #VisionLists / #VisionItems
```

Thời điểm của vật là **lúc chụp**, không phải lúc đầu dò trả lời, nên thời gian suy luận
không làm lệch vị trí vật trên băng tải (băng tải đã tính theo lúc chụp từ trước). Thời gian
suy luận chỉ cần ngắn hơn thời gian vật còn trong tầm robot.

## 4. Giao thức (Delta X Detector API)

- `GET /info` (tuỳ chọn) → `{"name": "...", "classes": {"0": "bottle"}}` (hoặc danh sách
  nhãn, đếm từ 0). App hỏi mỗi giây khi đầu dò chưa sẵn sàng, mỗi 15 s khi đã sẵn sàng
  (chờ tối đa 2 s), để biết **sẵn sàng**, hiện tên và các loại vật. Trả 404 vẫn tính là sẵn
  sàng.
- `POST /detect?job=<tên job>&width=<w>&height=<h>`, thân là JPEG
  (`Content-Type: image/jpeg`). Trả `200` và
  `{"objects": [{"class": 0, "box": [x1, y1, x2, y2], "confidence": 0.9, "label": "bottle"}]}`.
  Danh sách rỗng là câu trả lời hợp lệ.
- Mỗi vật: `class` (số nguyên, ổn định theo model), **một trong hai**: `box` (hộp thẳng,
  hai góc, như YOLO) hoặc `rbox` (`{cx, cy, w, h, angle}` hay `[cx, cy, w, h, angle]`);
  tuỳ chọn `confidence` (0–1, mặc định 1) và `label`. Pixel trong ảnh vừa gửi, gốc trên trái,
  y hướng xuống; app tự hiệu chuẩn.
- Góc của `rbox`: `w` là cạnh theo hướng `angle`, độ, **chiều kim đồng hồ trên màn hình**,
  như `RotatedRect` của OpenCV và YOLO OBB. App tự đổi sang hướng cạnh dài, ngược chiều kim
  đồng hồ, như vật tìm theo màu.
- Lỗi: mã khác 200 kèm `{"error": "..."}` (hoặc `{"detail": ...}` của FastAPI); app hiện
  "HTTP 500: ...".
- Mỗi job một ảnh một lúc: ảnh mới chỉ gửi khi câu trả lời của ảnh trước đã về.
- Chỉ HTTP thường (HTTPS bị từ chối khi lưu địa chỉ): đầu dò ở máy khác nằm trong mạng của
  máy.
- Client HTTP tối giản tự viết (`crates/deltax-vision/src/http.rs`, chỉ thư viện chuẩn):
  `Connection: close`, đọc thân theo `Content-Length`, chunked hoặc tới khi đóng.

## 5. Trong dữ liệu project (`vision.json`)

Một job chọn **cách tìm vật**: dựng sẵn (màu, độ sáng, như hiện nay) **hoặc** đầu dò bên
ngoài. Không trộn trong một job: hai cách tìm cùng một vật sẽ tranh nhau.

```jsonc
{
  "name": "Job 1",
  "detector": {                       // không có: dựng sẵn như hiện nay
    "kind": "external",
    "timeoutMs": 2000,                // quá hạn: detect() lỗi như camera không trả ảnh
    "minConfidence": 0.5,
    "maxImageWidth": 1280,            // ảnh rộng hơn được thu nhỏ trước khi gửi
    "url": null,                      // địa chỉ đầu dò, ví dụ "http://192.168.1.50:8000"
    "start": {                        // tuỳ chọn: app tự chạy đầu dò (mục 7)
      "command": "python",
      "args": ["yolov8_detect.py", "--model", "best.pt"],
      "folder": "detectors",
      "env": { "DELTAX_MODEL_PATH": "models/best.pt" }
    }
  },
  "parts": [
    { "id": 1, "name": "Chai", "color": "#e5484d",
      "finder": { "kind": "external", "type": 0 } },  // loại 0 của đầu dò → Type 1
    { "id": 2, "name": "Lon", "color": "#3e63dd",
      "finder": { "kind": "external", "type": 2 } }
  ]
}
```

- `Part.id` vẫn là **Type mà chương trình thấy**, giữ ổn định. Số loại của model có thể khác
  (YOLO đếm từ 0), nên có một bước ghép rõ ràng.
- Loại vật đầu dò trả mà job không có Part tương ứng: bỏ qua, đếm và hiện trong panel.
- Có `url` thì app hỏi ở đó (cổng của `url` cũng là `{port}` khi app tự chạy). Chỉ có
  `start` thì mỗi lần chạy app chọn một cổng trống trên `127.0.0.1`. Không có cả hai: job
  chưa có đầu dò.
- Kích thước mm của Part không bắt buộc với đầu dò. (Kiểm thêm kích thước để bắt lỗi đầu
  dò nhầm: để sau.)
- Hai Part trong một job không được dùng cùng một loại của đầu dò.
- Vật chạm mép vùng: "unclear", như với vật tìm theo màu.
- `#VisionItems.P` thêm `.Confidence` (0–1; vật app tự tìm có điểm khớp của nó). `.Label` vẫn là tên Part;
  `.Type`, `.X`, `.Y`, `.A`, `.W`, `.L`, `.Time`, `.Belt` giữ nguyên.

## 6. Giao diện (bước Parts)

1. Ở đầu bước Parts: **Tìm vật bằng**: `Màu / độ sáng` | `Đầu dò bên ngoài`.
2. Chọn đầu dò bên ngoài mà job chưa có đầu dò: ô **Đầu dò ở đâu?** với ba cách:
   - **Tạo đầu dò mẫu để bắt đầu**: app ghi `detectors/detector.py` (từ
     `examples/detectors/my_detector.py`) và `detectors/deltax_detector.py` vào thư mục
     project (không ghi đè file đã có), đặt lệnh `python3 detector.py` (Windows: `python`),
     cho phép và chạy luôn (người vận hành vừa bấm, đó là sự cho phép). Lệnh
     `vision_create_detector`.
   - **Nhập lệnh chạy**: ô lệnh của mục 7.
   - **Nhập địa chỉ**: đầu dò tự chạy riêng, bằng tay hoặc ở máy khác.
3. Ô trạng thái: **Sẵn sàng: tên** (xanh) hoặc **Chưa trả lời**, địa chỉ app hỏi (nút sao
   chép), số ảnh đã gửi / trả lời / lỗi, thời gian trả lời gần nhất, và lỗi bằng câu dễ hiểu.
4. **Chụp và dò**: vẽ khung các vật đầu dò thấy lên ảnh, kèm loại và độ tin cậy.
5. **Loại vật đầu dò báo** (từ `/info` hoặc từ kết quả): mỗi loại một dòng, nút
   **Thêm thành Part** tạo Part với tên = nhãn, màu tự chọn, Type mới.
6. Xem trực tiếp (Live) chạy theo nhịp của đầu dò: ảnh mới chỉ gửi khi kết quả cũ đã về, không
   xếp hàng.
7. **Ảnh để thử đầu dò**: nút **Lưu ảnh mẫu** chụp một ảnh và lưu đúng ảnh đầu dò sẽ nhận
   (vùng tìm kiếm, đã thu nhỏ theo *Send pictures at most*, JPEG) vào
   `detectors/samples/<tên-job>-<n>.jpg` của project. Lệnh `vision_save_detector_sample`
   (chỉ trong app, không có công cụ MCP).

**Để AI viết đầu dò.** Người dùng mở thư mục `detectors` trong trợ lý AI (Claude Code, Codex…)
và nói cần tìm gì. Để AI tự làm và tự kiểm được:

- **Tạo đầu dò mẫu** ghi thêm `AGENTS.md` (Codex và nhiều công cụ khác tự đọc) và
  `CLAUDE.md` (chỉ có `@AGENTS.md`, Claude Code tự đọc), lấy từ
  `examples/detectors/template/`: `find()` nhận gì, trả gì, toạ độ pixel và góc, luật (nạp model
  một lần, trả lời trong hạn, Python nào chạy, không sửa helper, không đổi số loại đang dùng),
  cách thử.
- `python3 detector.py --try [ảnh|thư mục…]` (trong `deltax_detector.py`, mặc định
  `samples/`): chạy `find()` như app, kiểm câu trả lời bằng đúng luật của app, in từng vật, vẽ
  khung vào `tried/` (cần Pillow), thoát mã 1 khi `find()` lỗi hoặc app sẽ từ chối. Nhờ vậy AI
  kiểm được mà không cần app, camera hay robot.

Các bước Image, Calibration, Output, Run giữ nguyên.

## 7. App tự chạy đầu dò (có trong bản đầu)

Người dùng có thể chỉ cần mở script trong terminal. Nếu muốn app tự bật:

- `detector.start` trong job: lệnh, tham số (`{host}`, `{port}` được thay bằng địa chỉ đầu
  dò phải trả lời: `127.0.0.1` và cổng trống app chọn, hoặc cổng của `url`), thư mục, biến
  môi trường. App bật khi project mở (đầu dò sẵn sàng trước khi chương trình chạy), tắt khi
  đóng project, xoá job, đổi lệnh hoặc thoát app; khởi động lại nếu nó tắt (tối đa 3 lần
  trong 1 phút, rồi chờ người vận hành). 60 dòng cuối của stdout + stderr hiện ngay trong
  ô "App tự chạy đầu dò" ở bước Vật (không đưa vào tab Output của chương trình).
- **An toàn:** project là file có thể tải từ mạng (thư viện mẫu online sau này). Một file
  project mà tự chạy lệnh thì chẳng khác gì chạy phần mềm lạ. Vì vậy **lần đầu** một lệnh xuất
  hiện, app hỏi người vận hành: *"Project này muốn chạy `python detectors/yolov8_detect.py`.
  Cho phép trên máy này?"*. Sự cho phép lưu trong cài đặt của máy (theo đường dẫn project +
  nội dung lệnh), **không** lưu trong project. Lệnh đổi thì hỏi lại.

Đã làm như sau (bước 3):

- Sự cho phép nằm trong `detector-approvals.json` ở thư mục dữ liệu của app: mỗi mục là
  đường dẫn project + toàn bộ `start` (lệnh, tham số, thư mục, biến). Project chép sang thư
  mục khác, mở trên máy khác, hoặc lệnh đổi một chữ: hỏi lại. Lệnh `vision_allow_detector`
  chỉ dùng được ở cửa sổ app trên chính máy đó; trình duyệt đã ghép đôi và AI không cho phép
  được. App chạy không cửa sổ thì dùng `deltax-pro remote detectors`.
- Người vận hành tự gõ lệnh ở bước Vật rồi bấm **Lưu và chạy**: đó là sự cho phép. Lệnh có
  sẵn trong project vừa mở: ô vàng "Project này muốn chạy lệnh sau trên máy này", hiện đủ
  lệnh, thư mục, biến, nút **Cho phép trên máy này và chạy**.
- Lệnh tìm trong PATH của app cộng các chỗ Python hay nằm (`/opt/homebrew/bin`,
  `/usr/local/bin`, `~/.local/bin`, `~/miniconda3/bin`…) vì app mở từ Dock trên macOS không
  thấy PATH của terminal. Không thấy thì báo và gợi ý ghi đường dẫn đầy đủ.
- Đầu dò nhận thêm `DELTAX_DETECTOR_HOST`, `DELTAX_DETECTOR_PORT`, `DELTAX_JOB`, và
  `PYTHONUNBUFFERED=1` (để output hiện ngay). `deltax_detector.py` tự đọc các biến này nên
  script không cần tham số.
- Python dừng vì thiếu module (`No module named 'cv2'`): lý do dừng kèm lệnh cài, với đúng
  python đã chạy (`/path/python3 -m pip install opencv-python`; đổi tên cv2, PIL, yaml,
  sklearn, skimage sang tên gói).
- Đầu dò mới chạy dưới 60 s mà chưa trả lời: lỗi của `detect()` nói thêm "có thể vẫn đang
  nạp model".
- Dừng: macOS/Linux gửi SIGTERM cho cả nhóm tiến trình, sau 1,5 s thì SIGKILL (script shell
  bật python cũng tắt theo). Windows: `taskkill /T /F` cả cây, không mở cửa sổ console.
- Code: `crates/deltax-vision/src/launch.rs`; test: `crates/deltax-vision/tests/detector_launch.rs`
  (tiến trình thật, chỉ trên macOS/Linux; đầu dò Python thật: `http.server` trơn, các script
  mẫu, đầu dò tạo từ mẫu, thiếu module).

## 8. An toàn khi chạy

- Không bao giờ dùng lại kết quả của ảnh cũ: mỗi yêu cầu HTTP có câu trả lời của riêng nó,
  quá hạn thì bỏ.
- Quá `timeoutMs` hoặc đầu dò không trả lời: `detect()` lỗi và **chỉ chương trình đó dừng**,
  như khi camera không trả ảnh. Robot, băng tải, chương trình khác giữ nguyên.
- Bảng theo dõi dùng chung (băng tải) không nhận vật khi đầu dò lỗi: `READY` cần cả ảnh mới
  lẫn kết quả mới.
- Đầu dò chỉ trả vị trí, **không bao giờ ra lệnh cho robot**. Mọi chuyển động vẫn đi qua
  chương trình và các luật an toàn của engine.
- App không mở cổng nào cho đầu dò: app là client. Đầu dò app tự chạy nghe `127.0.0.1`.
  Đầu dò ở máy khác thì người dùng tự mở cổng của nó trong mạng của máy.
- Câu trả lời bị giới hạn (số vật, độ dài nhãn, kích thước thân) để đầu dò lỗi không làm
  app treo.

## 9. Để sau

- HTTPS và token cho đầu dò ở máy khác ngoài mạng của máy.
- Gửi ảnh thô thay JPEG, gửi qua bộ nhớ chung để nhanh hơn với ảnh lớn.
- Đường viền / mặt nạ (segmentation) thay cho hộp chữ nhật.
- Đóng gói đầu dò thành module (WASM hoặc gói tải về) khi có hệ module.
- Công cụ MCP cho AI xem trạng thái đầu dò.

## 10. Kiểm thử (không cần phần cứng)

- **Đầu dò giả trong test Rust** (`tests/external_detector.rs`): một HTTP server trên
  loopback trả vị trí vật của camera giả lập (đã biết chính xác). Kiểm: toạ độ robot đúng,
  vùng cắt và thu nhỏ được đổi lại đúng, loại không có Part bị bỏ, `box` và `rbox`, trễ hạn /
  không chạy / trả sai định dạng / HTTP 500 dừng đúng chương trình và báo đúng câu.
- **Client HTTP** (`src/http.rs`): địa chỉ, mã hoá query, thân theo độ dài / chunked / tới
  khi đóng, bị từ chối khác với quá hạn.
- **Script mẫu**: `center_box.py`, `color_detect.py` (Pillow) và đầu dò tạo từ
  `my_detector.py` chạy thật qua app với camera tập; ảnh mẫu lưu từ camera tập rồi
  `--try` trên đó (và một câu trả lời sai phải bị báo, mã thoát 1). `yolov8_detect.py` không có test tự
  động (cần model, PyTorch); đã chạy tay với `yolov8n.pt` trên camera MacBook.

## 11. Các bước làm

1. ✅ Hợp đồng dữ liệu (`detector`, `Finder::External`, `.Confidence`) + `detect()` dùng đầu
   dò; test với đầu dò giả. Code: `crates/deltax-vision/src/external.rs`.
2. ✅ Giao diện bước Parts (mục 6). Khung ảnh có thêm `ignored`: vật đầu dò báo mà không
   Part nào nhận, vẽ xám. Lệnh `vision_detectors` cho trạng thái đầu dò. Mock có đầu dò tập
   cho camera tập. Code: `src/panels/vision/DetectorSection.tsx`.
3. ✅ App tự chạy đầu dò + hỏi cho phép (mục 7). Lệnh `vision_allow_detector`,
   `vision_run_detector`, `vision_create_detector`; trạng thái trong `ExternalState.runs`.
4. ✅ Tài liệu người dùng (`docs/user-guide.md`, mục *Parts found by an external detector*),
   mô tả API và script mẫu (`examples/detectors`: `deltax_detector.py`, `my_detector.py`,
   `center_box.py`, `color_detect.py`, `yolov8_detect.py`), CHANGELOG, README.
5. ✅ Đổi DXV1 sang HTTP (mục 2): bỏ server TCP và `dxv1.py`, thêm `http.rs`, `url` trong
   job, cổng trống cho từng lần chạy, nút tạo đầu dò mẫu, gợi ý `pip install`.
6. ✅ Cho AI viết đầu dò (mục 6): `AGENTS.md` / `CLAUDE.md`, nút **Lưu ảnh mẫu**,
   `--try`.

## 12. Đã chốt (2026-12-06)

1. **Không giữ DXV1**: đầu dò nói Delta X Detector API qua HTTP; app là client, không có cổng
   cố định nào của app.
2. **App tự chạy đầu dò có ngay trong bản đầu** (mục 7), kèm bước hỏi người vận hành cho phép
   trên từng máy.
3. **Một job chỉ một cách tìm**: màu / độ sáng **hoặc** đầu dò bên ngoài. Muốn cả hai thì
   tạo hai job trên cùng camera.
