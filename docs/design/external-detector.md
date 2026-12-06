# Thiết kế: Đầu dò bên ngoài cho Vision

Trạng thái: **đã làm xong cả 4 bước** (2026-12-06): dữ liệu, server DXV1, `detect()` dùng đầu dò, giao diện bước Parts, app tự chạy đầu dò sau khi người vận hành cho phép, tài liệu, script mẫu, test (mục 11).

## 1. Mục tiêu

Cho phép một chương trình nhận dạng chạy ngoài app (Python + YOLO, OpenCV, C#, C++, PLC…)
tìm vật trên ảnh camera của app, còn **mọi phần còn lại vẫn do app làm như với vật tìm theo
màu**: hiệu chuẩn sang toạ độ robot, thứ tự gắp, "At most", băng tải (thời điểm chụp,
encoder, mỗi vật liệt kê một lần), bảng theo dõi dùng chung, và `#VisionLists` /
`#VisionItems` cho `detect()` / `readDetection()` / `captureAndDetect`.

Không làm trong bản này: chạy AI bên trong app, module WASM, đầu dò trên máy khác qua mạng
LAN (xem mục 9).

## 2. Vì sao không tự viết giao thức mới

Phần mềm cũ đã có giao thức **DXV1** (`Delta-X-Software/docs/external-vision.md`) và các
script mẫu đang được dùng: `dxv1_client.py`, `receive_image_json.py`, `yolov8_detect.py`,
`aix_v1_detect.py`. Giữ **đúng DXV1** thì các script đó chạy với bản Pro **không phải sửa
một dòng**, người dùng cũ chuyển sang dễ. Những gì Pro cần thêm đều là trường tuỳ chọn, script
cũ bỏ qua được.

## 3. Luồng dữ liệu

```
Camera ─▶ app chụp ─▶ cắt theo vùng (Region) ─▶ JPEG ─▶ DXV1 "image" ─▶ đầu dò
                                                                        │ suy luận
app ◀── DXV1 "objects" (pixel trong ảnh đã gửi, loại vật, góc, độ tin cậy) ◀┘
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

## 4. Giao thức (DXV1, giữ nguyên)

- App là **TCP server**, chỉ nghe `127.0.0.1`, cổng mặc định **8844** như bản cũ (đổi được
  trong Settings). Đầu dò kết nối vào.
- App gửi `deltax\n`; đầu dò trả `ExternalVision DXV1\n`.
- Mỗi tin: `DXV1 <số byte JSON>\n<JSON UTF-8>`.
- App gửi `type: "image"` (JPEG base64, `frameId`, `requestId`, `trackingId`, `width`,
  `height`). Đầu dò trả **đúng một** `type: "objects"` với ba mã đó giữ nguyên.
- Mỗi vật: `type` (số nguyên, ổn định theo model), `x, y` (tâm), `w, h`, `angle`; tuỳ chọn
  `confidence`, `label`, `z`, `externalId`. Danh sách rỗng là câu trả lời hợp lệ.
- `coordinateSpace: "image"`: pixel trong ảnh vừa gửi, app tự hiệu chuẩn. `"conveyor"` /
  `"world"` bị từ chối kèm lý do, giống bản cũ với danh sách `detect()`: toạ độ đầu dò tự
  hiệu chuẩn không đi qua hiệu chuẩn của app nên không kiểm được.
- Góc: `w` là cạnh theo hướng `angle`, `angle` tính bằng độ, **chiều kim đồng hồ trên màn
  hình** (trục y hướng xuống), như `RotatedRect` của OpenCV; hộp YOLO có `angle = 0`, `w`
  nằm ngang. App tự đổi sang hướng cạnh dài, ngược chiều kim đồng hồ, như vật tìm theo màu.
- Ảnh mới chỉ gửi khi câu trả lời của ảnh trước đã về. Chương trình gửi
  `trackingId = -3` và `requestId` khác 0; panel gửi `-1` và `"0"` (xem trước), như bản cũ.

**Phần Pro thêm (tuỳ chọn, script cũ không cần biết):**

| Thêm | Ý nghĩa |
|---|---|
| `ExternalVision DXV1 job=<tên job>` ở dòng bắt tay | Đầu dò chỉ phục vụ job đó, để nhiều đầu dò cho nhiều job cùng lúc. Dòng cũ (không có `job=`) phục vụ mọi job dùng đầu dò bên ngoài, như bản cũ: chỉ một đầu dò như vậy. |
| Tin `image` có thêm `job`, `region` (vùng cắt, pixel ảnh gốc), `scale` | Để script ghi log hay vẽ lại. App vẫn tự đổi toạ độ, script không phải dùng. |
| Tin `hello` từ đầu dò: `{"type":"hello","name":"YOLOv8 bottles","classes":{"0":"bottle","2":"can"}}` | App hiện tên đầu dò và danh sách loại vật nó biết, để thêm Part bằng một cú bấm (mục 6). |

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
    "start": {                        // tuỳ chọn: app tự chạy đầu dò (mục 7)
      "command": "python",
      "args": ["detectors/yolov8_detect.py", "--host", "{host}", "--port", "{port}"],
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
- Kích thước mm của Part không bắt buộc với đầu dò. (Kiểm thêm kích thước để bắt lỗi đầu
  dò nhầm: để sau.)
- Hai Part trong một job không được dùng cùng một loại của đầu dò.
- Vật chạm mép vùng: "unclear", như với vật tìm theo màu.
- `#VisionItems.P` thêm `.Confidence` (0–1; vật tìm theo màu có 1). `.Label` vẫn là tên Part;
  `.Type`, `.X`, `.Y`, `.A`, `.W`, `.L`, `.Time`, `.Belt` giữ nguyên.

## 6. Giao diện (bước Parts)

1. Ở đầu bước Parts: **Tìm vật bằng**: `Màu / độ sáng` | `Đầu dò bên ngoài`.
2. Chọn đầu dò bên ngoài thì hiện ô trạng thái:
   - **Chưa kết nối**: địa chỉ để dán vào script (`127.0.0.1:8844`), nút sao chép, và lệnh mẫu
     `python yolov8_detect.py --host 127.0.0.1 --port 8844`.
   - **Đã kết nối**: tên đầu dò, thời gian trả lời gần nhất (ms), số ảnh đã gửi / số kết quả.
   - **Lỗi**: câu dễ hiểu và việc cần làm (sai định dạng, trả lời muộn, trả sai mã ảnh…).
3. **Chụp và dò**: vẽ khung các vật đầu dò thấy lên ảnh, kèm loại và độ tin cậy.
4. **Loại vật đầu dò đã thấy** (từ `hello` hoặc từ kết quả): mỗi loại một dòng, nút
   **Thêm thành Part** tạo Part với tên = nhãn, màu tự chọn, Type mới.
5. Xem trực tiếp (Live) chạy theo nhịp của đầu dò: ảnh mới chỉ gửi khi kết quả cũ đã về, không
   xếp hàng.

Các bước Image, Calibration, Output, Run giữ nguyên.

## 7. App tự chạy đầu dò (có trong bản đầu)

Người dùng có thể chỉ cần mở script trong terminal. Nếu muốn app tự bật:

- `detector.start` trong job: lệnh, tham số (`{host}`, `{port}` được thay), thư mục, biến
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
  chỉ có trong giao diện app, AI không có công cụ này.
- Người vận hành tự gõ lệnh ở bước Vật rồi bấm **Lưu và chạy**: đó là sự cho phép. Lệnh có
  sẵn trong project vừa mở: ô vàng "Project này muốn chạy lệnh sau trên máy này", hiện đủ
  lệnh, thư mục, biến, nút **Cho phép trên máy này và chạy**.
- Lệnh tìm trong PATH của app cộng các chỗ Python hay nằm (`/opt/homebrew/bin`,
  `/usr/local/bin`, `~/.local/bin`, `~/miniconda3/bin`…) vì app mở từ Dock trên macOS không
  thấy PATH của terminal. Không thấy thì báo và gợi ý ghi đường dẫn đầy đủ.
- Đầu dò nhận thêm `DELTAX_DETECTOR_HOST`, `DELTAX_DETECTOR_PORT`, `DELTAX_JOB`, và
  `PYTHONUNBUFFERED=1` (để output hiện ngay).
- Dừng: macOS/Linux gửi SIGTERM cho cả nhóm tiến trình, sau 1,5 s thì SIGKILL (script shell
  bật python cũng tắt theo). Windows: `taskkill /T /F` cả cây, không mở cửa sổ console.
- Code: `crates/deltax-vision/src/launch.rs`; test: `crates/deltax-vision/tests/detector_launch.rs`
  (tiến trình thật, chỉ trên macOS/Linux; có một đầu dò Python thật kết nối DXV1).

## 8. An toàn khi chạy

- Không bao giờ dùng lại kết quả của ảnh cũ: kết quả phải mang đúng `frameId` /
  `requestId` vừa gửi; sai hoặc trễ thì bỏ, ghi "kết quả cũ bị bỏ qua".
- Quá `timeoutMs` hoặc mất kết nối: `detect()` lỗi và **chỉ chương trình đó dừng**, như khi
  camera không trả ảnh (đã làm ở bản 1.0.0-beta.1). Robot, băng tải, chương trình khác giữ
  nguyên.
- Bảng theo dõi dùng chung (băng tải) không nhận vật khi đầu dò mất kết nối: `READY` cần cả
  ảnh mới lẫn kết quả mới.
- Đầu dò chỉ trả vị trí, **không bao giờ ra lệnh cho robot**. Mọi chuyển động vẫn đi qua
  chương trình và các luật an toàn của engine.
- Server chỉ nghe `127.0.0.1`. DXV1 không có mật khẩu, nên không mở ra mạng trong bản này.

## 9. Để sau

- Đầu dò trên máy khác (LAN): cần thêm token ở dòng bắt tay; máy chủ chỉ bật khi người vận
  hành bật trong Settings.
- Gửi ảnh thô thay JPEG, gửi qua bộ nhớ chung để nhanh hơn với ảnh lớn.
- Đường viền / mặt nạ (segmentation) thay cho hộp chữ nhật.
- Đóng gói đầu dò thành module (WASM hoặc gói tải về) khi có hệ module.
- Công cụ MCP cho AI xem trạng thái đầu dò.

## 10. Kiểm thử (không cần phần cứng)

- **Đầu dò giả trong test Rust**: kết nối qua loopback, trả vị trí vật của camera giả lập
  (đã biết chính xác vị trí từng vật). Kiểm: toạ độ robot đúng, vùng cắt và thu nhỏ được đổi
  lại đúng, loại không có Part bị bỏ, trễ hạn / sai mã ảnh / ngắt kết nối dừng đúng chương
  trình.
- **Băng tải giả lập**: chạy lại chương trình gắp trên băng tải mẫu với đầu dò giả có độ trễ
  200 ms; đầu tool phải trùng vật như khi tìm theo màu.
- **Tương thích**: test `the_sample_detector_of_delta_x_software_works_unchanged` chạy
  nguyên `receive_image_json.py --demo-boxes` của phần mềm cũ khi biến môi trường
  `DXV1_LEGACY_SCRIPT` trỏ tới nó (không chép file cũ vào repo).
- **Script mẫu cho người dùng**: `examples/detectors/color_detect.py`, chỉ cần Python, tìm
  vật theo màu bằng tay để thử toàn bộ đường đi; và hướng dẫn chạy YOLOv8.

## 11. Các bước làm

1. ✅ Hợp đồng dữ liệu (`detector`, `Finder::External`, `.Confidence`) + server DXV1
   + `detect()` dùng đầu dò; test với đầu dò giả. **Đến đây chương trình đã gắp được bằng
   YOLO**, cấu hình bằng tay trong `vision.json`. Code: `crates/deltax-vision/src/external.rs`,
   test: `crates/deltax-vision/tests/external_detector.rs`.
2. ✅ Giao diện bước Parts (mục 6). Khung ảnh có thêm `ignored`: vật đầu dò báo mà không
   Part nào nhận (không có Part, Part tắt, độ tin cậy thấp), vẽ xám trên ảnh. Lệnh
   `vision_detectors` cho trạng thái đầu dò (panel hỏi mỗi giây khi job dùng đầu dò; cổng
   bị chiếm thì thử mở lại). Đổi cách tìm khi job đã có Part thì hỏi trước rồi xoá Part.
   Mock có đầu dò tập "Practice YOLO" cho camera tập. Code: `src/panels/vision/DetectorSection.tsx`.
3. ✅ App tự chạy đầu dò + hỏi cho phép (mục 7). Lệnh `vision_allow_detector`,
   `vision_run_detector`; trạng thái từng đầu dò trong `ExternalState.runs`. Giao diện:
   `DetectorLaunch` trong `src/panels/vision/DetectorSection.tsx`.
4. ✅ Tài liệu người dùng (`docs/user-guide.md`, mục *Parts found by an external detector*),
   script mẫu và mô tả giao thức (`examples/detectors`: `dxv1.py`, `center_box.py`,
   `color_detect.py` dùng Pillow, `yolov8_detect.py`), CHANGELOG, README; ví dụ `dxsim`
   trong README chuyển sang cổng 8850. `center_box.py` và `color_detect.py` có test chạy
   thật với server DXV1 và camera tập; `yolov8_detect.py` chưa chạy thử (cần model,
   PyTorch). Script mẫu dùng Pillow thay cho "chỉ cần Python" của mục 10: giải mã JPEG bằng
   Python thuần quá chậm; `center_box.py` là bản chỉ cần Python.

## 12. Đã chốt (2026-12-06)

1. **Cổng mặc định 8844**, như phần mềm cũ: script cũ chạy luôn. Ví dụ của `dxsim` trong
   README đổi sang cổng khác.
2. **App tự chạy đầu dò có ngay trong bản đầu** (mục 7), kèm bước hỏi người vận hành cho phép
   trên từng máy.
3. **Một job chỉ một cách tìm**: màu / độ sáng **hoặc** đầu dò bên ngoài. Muốn cả hai thì
   tạo hai job trên cùng camera.
