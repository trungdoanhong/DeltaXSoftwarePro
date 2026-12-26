//! The language reference in Vietnamese: one summary for each keyword, command and function
//! of GScript (device commands stay as the device documents them, in English). The app shows
//! these when its language is Vietnamese; AI assistants read the English.
//!
//! A test keeps this table and the English reference the same list: an entry added to the
//! language needs its Vietnamese here.

use deltax_contract::{ReferenceCategory, ReferenceItem};

/// Said after the summary of an entry that needs a feature this version does not have.
const NEEDS_FEATURE_EN: &str = " Needs a feature that is not part of this version.";
const NEEDS_FEATURE_VI: &str = " Cần một tính năng chưa có trong phiên bản này.";

const K: ReferenceCategory = ReferenceCategory::Keyword;
const P: ReferenceCategory = ReferenceCategory::Primitive;
const F: ReferenceCategory = ReferenceCategory::Function;

/// category, name, summary
const VI: &[(ReferenceCategory, &str, &str)] = &[
    // ── keywords ──
    (K, "IF", "Chạy khối lệnh phía sau khi điều kiện đúng (khác 0). Có THEN thì chạy một lệnh ngay trên cùng dòng."),
    (K, "THEN", "Ngăn cách điều kiện của IF hoặc ELIF với lệnh viết trên cùng dòng."),
    (K, "ELIF", "Một điều kiện khác, chỉ xét khi điều kiện của IF và các ELIF trước đều sai."),
    (K, "ELSE", "Khối lệnh chạy khi không điều kiện IF hay ELIF nào đúng."),
    (K, "ENDIF", "Kết thúc khối IF."),
    (K, "FOR", "Lặp lại một khối lệnh trong khi biến đếm đi từ giá trị đầu đến giá trị cuối (tính cả hai đầu)."),
    (K, "EACH", "Lặp lại một khối lệnh cho từng phần tử có giá trị X của một danh sách (#List.0, #List.1, …). #item là số thứ tự của phần tử, từ 0; các giá trị của nó là #item_current_X, _Y, _Z. Đọc một phần tử bất kỳ bằng biến đếm: #List.#Index.X."),
    (K, "IN", "Chỉ ra danh sách của vòng lặp FOR EACH."),
    (K, "TO", "Cho giá trị cuối của biến đếm FOR."),
    (K, "STEP", "Lượng cộng thêm vào biến đếm FOR sau mỗi lượt. Có thể âm, không được bằng 0."),
    (K, "ENDFOR", "Kết thúc khối FOR."),
    (K, "WHILE", "Lặp lại một khối lệnh chừng nào điều kiện còn đúng."),
    (K, "ENDWHILE", "Kết thúc khối WHILE."),
    (K, "BREAK", "Thoát khỏi vòng lặp FOR hoặc WHILE trong cùng."),
    (K, "CONTINUE", "Bỏ qua phần còn lại của lượt này trong vòng lặp FOR hoặc WHILE trong cùng."),
    (K, "SWITCH", "Chạy nhánh CASE có giá trị bằng giá trị đã cho, hoặc DEFAULT. Các nhánh không chạy tràn sang nhau."),
    (K, "CASE", "Một nhánh của SWITCH."),
    (K, "DEFAULT", "Nhánh của SWITCH chạy khi không CASE nào khớp."),
    (K, "ENDSWITCH", "Kết thúc khối SWITCH."),
    (K, "FUNCTION", "Định nghĩa một hàm. Gọi hàm trên một dòng riêng (kể cả sau IF ... THEN): Name(đối số), hoặc #Result = #Name(đối số) để giữ giá trị RETURN của nó. Sau đó dùng #Result trong điều kiện và phép tính: không gọi được hàm bên trong một biểu thức (IF Name(...), assert(Name(...), ...), #A = #Name(...) + 1, G01 X[Name(...)]), trình kiểm tra sẽ báo lỗi (GS1412). Trong biểu thức, một hàm toán học cùng tên vẫn giữ nghĩa toán học của nó."),
    (K, "ENDFUNCTION", "Kết thúc phần định nghĩa FUNCTION."),
    (K, "RETURN", "Thoát khỏi hàm đang chạy, có thể trả một giá trị về cho nơi gọi."),
    (K, "LOCAL", "Khai báo một biến chỉ tồn tại bên trong hàm đang chạy."),
    (K, "LABEL", "Đánh dấu một dòng làm đích cho JUMP."),
    (K, "JUMP", "Chạy tiếp từ dòng sau một LABEL trong cùng khối."),
    (K, "GOTO", "Chạy tiếp từ dòng được đánh số N<số dòng> trong cùng khối."),
    (K, "SELECT", "Chọn một thiết bị làm đích cho các dòng không ghi tên thiết bị phía sau, và làm thiết bị mặc định của nhóm nó. Một dòng có tên thiết bị đứng đầu (conveyor0 M311 50) cũng làm vậy: G-code thường sau nó sẽ đi tới thiết bị đó cho tới khi gặp tên thiết bị khác hoặc SELECT, nên hãy viết SELECT robot0 (hoặc robot0 G01 ...) để gửi lệnh di chuyển cho robot trở lại. M-code của một nhóm đi tới thiết bị mặc định của nhóm đó: M310-M315 băng tải, M316-M319 và M422 encoder, M320-M323 slider."),
    (K, "MOVE", "Trong chế độ G90, di chuyển theo đường thẳng đến điểm đã đặt tên. Elbot dùng hướng dụng cụ đã dạy khi điểm có đủ W, U và V. Thêm XYZ để giữ hướng hiện tại riêng cho lần di chuyển này. Trong chế độ G91, các tọa độ là độ dịch chuyển tương đối."),
    (K, "SYNC", "Cho robot bám theo một băng tải chạy với vận tốc (vx, vy, vz) mm/s. Từ dòng này, toạ độ của các lệnh di chuyển là toạ độ trên vật mà băng tải mang, tính theo chỗ vật nằm lúc SYNC chạy, và F là tốc độ dọc theo vật; G02/G03 và G04 cũng bám theo vật. Có AT t thì toạ độ là chỗ vật nằm ở thời điểm t: đưa vào #VisionItems.P.Time của một vật mà Vision thấy để gắp nó ở chỗ ảnh đã thấy. SYNC OFF kết thúc việc bám (phần mềm tự làm khi chương trình kết thúc). Không ghi tên robot thì SYNC áp cho robot mà các lệnh di chuyển của chương trình đang gửi tới. Jog, Đi tới và G91 chờ tới SYNC OFF; Về gốc và DỪNG kết thúc việc bám."),
    (K, "PATH", "Trên tay máy sáu khớp: các lệnh di chuyển viết giữa PATH BEGIN và PATH END (G01, G02 và G03, mỗi dòng một lệnh; vòng lặp và biến có thể viết chúng) được gửi cho robot thành một đường, robot chạy liền một mạch mà không dừng ở từng điểm, như khi kéo một đường keo quanh một vật. Đầu dụng cụ đi đúng các đoạn thẳng và cung tròn, chạy chậm lại ở góc gắt và dừng ở chỗ đường quay ngược lại. F là tốc độ dọc theo đường, A là gia tốc, chỉ dùng cho đường này; OUT D2 S200 E100 bật ngõ ra D2 200 ms trước khi tay máy bắt đầu chạy và tắt 100 ms sau khi nó dừng. Mỗi lệnh được kiểm tra tính từ chỗ lệnh trước nó kết thúc, trước khi có gì chuyển động; khi đang dùng một khung làm việc thì toạ độ viết theo khung đó. Bên trong khối chỉ có lệnh di chuyển và không ghi F; một đường có nhiều nhất 5000 lệnh và chạy được khoảng một phút. Robot nhận đường này thành một dòng, PATH F40 | G01 … | G01 …, dòng mà cửa sổ Console cũng nhận."),
    (K, "M98", "Gọi một lệnh có sẵn hoặc một chương trình con định nghĩa bằng dòng O<tên>."),
    (K, "M99", "Trở về từ chương trình con. M99 cuối cùng ở mức ngoài sau O<tên> kết thúc phần định nghĩa của nó."),
    (K, "#io0.Signal", "Giá trị của một tín hiệu của PLC hoặc mô-đun I/O, theo lần đọc gần nhất (bit là 0 hoặc 1). Khi thiết bị chưa kết nối thì không có giá trị: một điều kiện dùng nó sẽ dừng chương trình."),
    (K, "io0 Signal=value", "Ghi một tín hiệu của PLC hoặc mô-đun I/O và chờ tới khi thiết bị nhận được. Giá trị có thể là biểu thức trong ngoặc vuông. Ghi vào tín hiệu chỉ-đọc sẽ dừng chương trình."),
    (K, "#device0.Text", "Dòng cuối cùng mà một thiết bị văn bản tự gửi (máy đọc mã vạch, cân): cả dòng, số đầu tiên trong dòng, và số dòng đã nhận từ lúc kết nối."),
    (K, "#robot0.I0", "Một ngõ vào số hoặc ngõ vào tương tự của robot, theo lần đọc gần nhất (M07) hoặc do robot tự báo."),
    (K, "#PLC.In0", "Các bit và word tự do của cửa PLC: PLC ghi In và InWord, chương trình ghi Out và OutWord để PLC đọc."),
    // ── commands ──
    (P, "send", "Gửi một lệnh tới một thiết bị, chờ lệnh xong và có thể lưu câu trả lời."),
    (P, "sendGcode", "Giống send: gửi một dòng G-code tới một thiết bị và chờ lệnh xong."),
    (P, "assert", "Dừng chương trình với thông báo đã cho khi điều kiện sai. #Checked trong đó là dấu kiểm của riêng chương trình này: một người đánh dấu nó cạnh nút Chạy."),
    (P, "waitUntil", "Chờ tới khi điều kiện đúng; dừng chương trình nếu hết thời gian chờ trước."),
    (P, "updateTracking", "Ghi lại các biến danh sách theo chỗ các vật đang nằm lúc này (#<list>.0.X … và #<list>.Time). Giữa hai lần chụp, các vật vẫn đi theo băng tải dù có gọi lệnh này hay không."),
    (P, "captureAndDetect", "Chụp một ảnh bằng một job Vision và cập nhật bảng các vật của nó: mỗi vật có một số (UID) giữ nguyên khi băng tải chở nó đi, và có thể được nhận (claim) khi hai ảnh liên tiếp đều thấy nó. Bảng hiện ra thành #<list>.Count, #<list>.0.X, .Y, .A, .UID, .Type, .State … (tên danh sách của job) và #Tracking.<n>.State, .LastCommittedFrameId …. Chạy nó trong một vòng lặp, ở một chương trình duy nhất. Job đặt chụp sau mỗi bao nhiêu mm băng tải sẽ chờ băng chạy đủ quãng đó; job đặt chụp khi cảm biến báo sẽ lấy mọi ảnh từ lần gọi trước (chờ tối đa 0,2 s để có một ảnh). Ảnh chụp đúng lúc encoder của băng tải không báo vị trí (báo trễ) bị bỏ qua và được đếm ở #Tracking.<n>.FramesSkipped; chương trình chỉ dừng khi encoder ngừng báo hẳn. t là một job Vision: tên của nó trong ngoặc kép, hoặc số thứ tự (0 là job đầu tiên trong bảng Vision)."),
    (P, "claimObject", "Giao một vật trong vùng cho một chủ (mỗi robot một tên): vật đã đi xa nhất theo băng tải mà chưa ai giữ. #result.Found bằng 1 khi có vật, kèm .UID, .X, .Y, .A, .Directed (1 khi đo được hướng đủ 360 độ), .Type, .Time (lúc này) và .Belt (vận tốc băng tải): SYNC #result.Belt AT #result.Time để bám theo nó. Hai chương trình không bao giờ nhận cùng một vật. Quyền giữ kéo dài leaseMs (30 s nếu không ghi); hỏi lại sẽ gia hạn. #result.Status cho biết vì sao không có vật nào (VISION_STALE: 2 s không có ảnh). type -1 hoặc bỏ trống: loại nào cũng được. Trên băng tải đang chạy, vật mà robot không kịp tới và gắp trước khi nó ra khỏi tầm với (tính từ chỗ đầu dụng cụ, tốc độ robot và tốc độ băng) được để lại cho robot phía sau, nên vùng có thể là cả tầm với của robot. which: \"good\" (mặc định) giao vật đạt hoặc không có kiểm tra, \"failed\" giao vật không đạt, \"any\" giao cả hai. t là một job Vision: tên của nó trong ngoặc kép, hoặc số thứ tự (0 là job đầu tiên trong bảng Vision)."),
    (P, "releaseObject", "Trả lại một vật đã nhận mà chưa gắp: chủ khác có thể nhận nó. Chương trình dừng với lỗi nếu chủ đó không giữ vật."),
    (P, "completeObject", "Vật đã nhận đã được gắp: không giao lại cho ai nữa. Trên băng tải nó vẫn ở trong danh sách với trạng thái PICKED cho tới khi đi khỏi. Chương trình dừng với lỗi nếu chủ đó không giữ vật (quyền giữ đã hết hạn)."),
    (P, "objectsInArea", "Liệt kê các vật trong một vùng có thể nhận ngay lúc này: #result.Count, #result.0.UID, .X, .Y …. Lệnh này không giữ chỗ vật nào; dùng claimObject để nhận một vật. which: \"good\" (mặc định) giao vật đạt hoặc không có kiểm tra, \"failed\" giao vật không đạt, \"any\" giao cả hai."),
    (P, "setObjectOffset", "Dời chỗ gắp một vật đã nhận (mm, và độ): mọi vị trí sau đó của vật được cộng thêm độ dời này. Chỉ chủ đang giữ vật mới được làm."),
    (P, "removeObject", "Giống completeObject, và vật cũng bị bỏ khỏi danh sách mà các chương trình nhìn thấy."),
    (P, "syncDelay", "Cho robot dừng chờ trong khi vẫn bám theo băng tải."),
    (P, "delay", "Tạm dừng chương trình mà không gửi gì tới thiết bị."),
    (P, "waitSensor", "Chờ lần tới cảm biến của băng tải của job t thấy một vật (Vision, bước Đầu ra, Băng tải → Cảm biến). Ứng dụng giữ mọi lúc cảm biến chuyển trạng thái và vị trí băng tải lúc đó, nên chương trình đến muộn cũng không sót, và đặt vật từ đúng lúc cảm biến thấy chứ không phải lúc chương trình hỏi. #result.Found bằng 1 kèm .Time và .Travel (quãng băng tải đã chạy lúc đó), .Count (số lần đã chuyển) và .Waiting (số lần còn giữ); bằng 0 khi hết thời gian chờ (60 s nếu không ghi). .Status cho biết vì sao không đọc được cảm biến."),
    (P, "addCarton", "Đưa các ô của một thùng mà cảm biến đã thấy (#seen từ waitSensor) vào danh sách của job t, ở chỗ băng tải đã mang chúng tới: mỗi điểm của #places là một ô, một khay dạy khi thùng đứng đúng chỗ cảm biến thấy (mép trước ở cảm biến), theo toạ độ của job (job không có camera: robot đầu tiên của dự án). Các ô được nhận như vật (claimObject, completeObject). Danh sách đếm thùng: #<list>.Cartons.Seen, .Full, .Short (ra khỏi tầm mọi robot mà còn ô trống), .Open, và .Last (.Id, .Full, .Places, .Empty) cho thùng vừa xong."),
    (P, "addObject", "Đưa một vật vào danh sách bằng tay, sẵn sàng để nhận: vào job Vision xuất ra danh sách đó (vật sẽ đi theo băng tải của job), hoặc vào một danh sách riêng mà claimObject(\"list\", …) đọc. Dùng để thử chương trình khi không có camera, hoặc cho các vật mà chương trình khác tìm thấy."),
    (P, "clearObjects", "Bỏ mọi vật ra khỏi một danh sách. Với băng tải có cảm biến, những lần cảm biến chuyển trạng thái mà chưa chương trình nào lấy cũng bị bỏ: một dây chuyền chạy lại từ đầu với lệnh này sẽ không nhận các thùng đã đi qua lúc không có gì chạy."),
    (P, "deleteFirstObject", "Bỏ vật đầu tiên ra khỏi danh sách mà chương trình này dùng gần nhất."),
    (P, "deleteObject", "Bỏ một vật ra khỏi danh sách mà chương trình này dùng gần nhất, theo vị trí của nó trong danh sách (từ 0)."),
    (P, "pauseCamera", "Giữ lại để chương trình của Delta X Software 2 chạy được: lệnh không làm gì. Ở đây camera chỉ chụp khi chương trình yêu cầu (captureAndDetect)."),
    (P, "captureCamera", "Chụp một ảnh cho việc theo dõi mà chương trình này dùng gần nhất (theo dõi 0 nếu chưa có): giống captureAndDetect."),
    (P, "resumeCamera", "Giữ lại để chương trình của Delta X Software 2 chạy được: lệnh không làm gì. Hãy chụp bằng captureAndDetect trong một vòng lặp."),
    (P, "logMessage", "In một thông báo hoặc một giá trị ra phần kết quả của chương trình."),
    (P, "syncConveyor", "Cờ cũ, được chấp nhận cho chương trình cũ. Không có tác dụng."),
    (P, "stopSyncConveyor", "Cờ cũ, được chấp nhận cho chương trình cũ. Không có tác dụng."),
    (P, "detect", "Chụp một ảnh bằng một job Vision và lưu các vật tìm thấy, theo toạ độ robot, vào #VisionLists.<list>: .Count, rồi .0.X, .0.Y, .0.A (góc; với vật tìm theo hình dạng là hướng của nó trên cả vòng tròn nếu có), .0.Type, .0.Label … cho từng vật theo thứ tự gắp. Vật được kiểm tra loại còn có .Pass (1 đạt, 0 không đạt), .Failed (tên các phép kiểm tra không đạt) và .Checks.<tên> (từng giá trị đo được); mã in đã đọc có .Text (nội dung) và .Code (QR, DataMatrix, Code128, EAN13, UPCA hoặc Code39). Không ghi \"list\" thì dùng tên danh sách của job. \"job\" có thể là một vai trò do các sản phẩm đặt tên (cài đặt vận hành): job của sản phẩm đang được chọn. Với job có vật đi trên băng tải, chỉ những vật chưa có trong ảnh trước mới được trả về, mỗi vật kèm .Time (lúc chụp) và .Belt (vận tốc băng tải) cho SYNC … AT."),
    (P, "practiceFeed", "Nạp ba thanh nằm rải trên bàn rung ảo và dọn khay nhận. Truyền chuỗi keep để giữ các vật đã đặt. Chỉ dùng với D600 bốn trục giả lập và job Practice. Không kích ngõ ra thật."),
    (P, "readDetection", "Chép vật số index (từ 0) của một danh sách detect sang #VisionItems.<item>: .Found bằng 1 khi có vật đó, rồi .X, .Y, .A, .W, .L, .Type, .Label, .Confidence (và .Z, đỉnh của vật trong thùng; .Time, .Belt trên băng tải). Vị trí theo toạ độ của robot được hiệu chuẩn đầu tiên với camera; khi robot khác gắp vật, thêm \"own\" để nhận theo toạ độ của robot mà chương trình điều khiển (camera cũng phải được hiệu chuẩn với robot đó)."),
    (P, "waitForPart", "Trên băng tải: chờ tới khi vật #VisionItems.<item> đi tới `from` theo trục X hoặc Y của robot (theo encoder của băng tải nếu job có), rồi ghi chỗ nó đang nằm vào X, Y và Time của nó. #VisionItems.<item>.Missed thành 1 khi vật đã đi quá `to`: quá muộn để gắp."),
    (P, "logPart", "Ghi vật #VisionItems.<item> vào sổ sản xuất của lần chạy: loại của nó, đạt hay không đạt và các phép kiểm tra không đạt, nội dung mã, từng giá trị đo được, chỗ nó nằm (và ảnh của vật không đạt, nếu job có lưu). Gọi một lần cho mỗi vật mà chương trình đã xử lý xong. Chương trình chạy từ trình soạn thảo là chạy thử: không ghi gì."),
    (P, "selectProduct", "Chọn sản phẩm mà cell làm: tên, mã (đặt trong cài đặt vận hành) hoặc số thứ tự (từ 1). Từ đó, job Vision được gọi theo vai trò của sản phẩm (detect(\"Top camera\")) là job của sản phẩm mới. Khi cell đang chạy, chỉ chọn được sản phẩm chạy cùng các chương trình: lần chạy kết thúc như một lần đổi mã hàng và lần chạy sau tiếp tục."),
    (P, "useTool", "Trên cánh tay sáu khớp: từ đây robot mang dụng cụ này trong danh sách của nó (Điều khiển → Vật cản và dụng cụ): các lệnh di chuyển sau đó đưa đầu của dụng cụ này tới chỗ chúng ghi, và vị trí đọc được là của đầu nó. Lựa chọn được giữ làm cài đặt của robot, như khi chọn trong bảng Điều khiển. Đổi dụng cụ khi robot đứng yên và không có gì đang bám theo băng tải."),
    (P, "useFrame", "Trên cánh tay sáu khớp: các lệnh di chuyển sau đó nằm trong hệ toạ độ phôi này (Điều khiển → Hệ toạ độ phôi: dạy bằng ba điểm trên đồ gá hay pallet): X Y Z tính từ gốc của nó theo các trục của nó, W U V xoay theo nó. Khi đồ gá dời đi, dạy lại ba điểm của hệ và chương trình vẫn tới đúng các chỗ trên đồ gá. useFrame() không có tên thì trở về toạ độ của chính robot. Vị trí đọc được vẫn là toạ độ của chính robot."),
    // ── functions ──
    (F, "sin", "Sin của một góc tính bằng độ."),
    (F, "cos", "Cos của một góc tính bằng độ."),
    (F, "tan", "Tan của một góc tính bằng độ."),
    (F, "atan", "Arctan, tính bằng độ."),
    (F, "atan2", "Góc của điểm (x, y), tính bằng độ."),
    (F, "sqrt", "Căn bậc hai."),
    (F, "abs", "Giá trị tuyệt đối."),
    (F, "round", "Số nguyên gần nhất (số có phần lẻ 0,5 làm tròn ra xa số 0)."),
    (F, "floor", "Số nguyên lớn nhất không vượt quá giá trị."),
    (F, "ceil", "Số nguyên nhỏ nhất không nhỏ hơn giá trị."),
    (F, "min", "Giá trị nhỏ hơn trong hai giá trị."),
    (F, "max", "Giá trị lớn hơn trong hai giá trị."),
    (F, "pow", "Luỹ thừa của cơ số."),
    (F, "log", "Logarit tự nhiên."),
    (F, "log10", "Logarit cơ số 10."),
    (F, "exp", "e mũ một giá trị."),
    (F, "Map", "Biến đổi một điểm bằng một biến ma trận (\"m11,m12,m21,m22,dx,dy\" hoặc ma trận 3x3). Kết quả là một điểm có .X và .Y."),
    (F, "cloudPointAddCalibration", "Thêm một điểm hiệu chuẩn ghép vị trí trên camera với vị trí của robot."),
    (F, "cloudPointTransformX", "X của robot ứng với một vị trí trên camera."),
    (F, "cloudPointTransformY", "Y của robot ứng với một vị trí trên camera."),
    (F, "cloudPointTransformZ", "Z của robot ứng với một vị trí trên camera."),
    (F, "cloudPointGetConfidence", "Độ tin cậy (0 tới 1) của phép ánh xạ tại một vị trí trên camera."),
    (F, "cloudPointGetError", "Sai số ước tính của phép ánh xạ tại một vị trí trên camera."),
    (F, "cloudPointGetCount", "Số điểm hiệu chuẩn."),
    (F, "cloudPointIsValid", "1 khi phép ánh xạ dùng được, ngược lại 0."),
    (F, "cloudPointClear", "Xoá mọi điểm hiệu chuẩn."),
    (F, "cloudPointBuildGrid", "Dựng lưới nội suy từ các điểm hiệu chuẩn."),
    (F, "cloudPointValidate", "Kiểm tra phép ánh xạ trên một phần các điểm của chính nó; trả về sai số."),
    (F, "cloudPointSave", "Lưu các điểm hiệu chuẩn ra file."),
    (F, "cloudPointLoad", "Nạp các điểm hiệu chuẩn từ file."),
    (F, "cloudPointExport", "Chép các điểm hiệu chuẩn vào biến."),
    (F, "cloudPointImport", "Đọc các điểm hiệu chuẩn từ biến."),
    (F, "cloudPointRemove", "Xoá một điểm hiệu chuẩn."),
    (F, "cloudPointUpdate", "Thay một điểm hiệu chuẩn."),
    (F, "cloudPointGetImageX", "X trên camera của một điểm hiệu chuẩn."),
    (F, "cloudPointGetImageY", "Y trên camera của một điểm hiệu chuẩn."),
    (F, "cloudPointGetImageZ", "Z trên camera của một điểm hiệu chuẩn."),
    (F, "cloudPointGetRealX", "X của robot ở một điểm hiệu chuẩn."),
    (F, "cloudPointGetRealY", "Y của robot ở một điểm hiệu chuẩn."),
    (F, "cloudPointGetRealZ", "Z của robot ở một điểm hiệu chuẩn."),
    (F, "cloudPointGetPointConfidence", "Độ tin cậy của một điểm hiệu chuẩn."),
    (F, "cloudPointGetPointError", "Sai số của một điểm hiệu chuẩn."),
    (F, "GetObjectInArea", "Cách cũ để hỏi những vật nằm giữa hai giới hạn X (hoặc Y_MIN, Y_MAX): kết quả có .Count và .0.UID, .0.X, .0.Y … giống objectsInArea, lệnh mà chương trình mới dùng. Lệnh này không giữ chỗ vật nào. t là một job Vision: tên của nó trong ngoặc kép, hoặc số thứ tự (0 là job đầu tiên trong bảng Vision)."),
];

/// Give every entry of the language its Vietnamese summary.
pub(crate) fn add_vietnamese(items: &mut [ReferenceItem]) {
    for item in items
        .iter_mut()
        .filter(|item| item.category != ReferenceCategory::DeviceCommand)
    {
        if let Some((_, _, vi)) = VI
            .iter()
            .find(|(category, name, _)| *category == item.category && *name == item.name)
        {
            let mut summary = vi.to_string();
            if item.summary.ends_with(NEEDS_FEATURE_EN) {
                summary.push_str(NEEDS_FEATURE_VI);
            }
            item.summary_vi = Some(summary);
        }
    }
}

#[cfg(test)]
pub(crate) fn table() -> impl Iterator<Item = (ReferenceCategory, &'static str)> {
    VI.iter().map(|(category, name, _)| (*category, *name))
}
