// Dictionary: roles (operator, engineer), the engineer password, the remote door (the
// interface in a browser on the cell's network) and pairing a browser with it.
// OWNER: ui-access.
// Every key needs both languages; keep the same key order in `en` and `vi`.
import type { Dicts } from "./index";

export const access: Dicts = {
  en: {
    "access.intro":
      "Who may do what. An operator runs the cell from the operator screen. An engineer sets it up and programs it.",

    // ── the engineer password ──
    "access.password": "Engineer password",
    "access.password.state": "Password",
    "access.password.set": "Set",
    "access.password.unset": "Not set",
    "access.password.set.hint": "Leaving the operator screen asks for it, here and in a paired browser.",
    "access.password.unset.hint":
      "Anyone at this computer can leave the operator screen. A paired browser stays an operator.",
    "access.password.current": "Current password",
    "access.password.choose": "Password",
    "access.password.new": "New password",
    "access.password.again": "Type it again",
    "access.password.save": "Set password",
    "access.password.change": "Change password",
    "access.password.remove": "Remove password",
    "access.password.remove.body":
      "Without a password, anyone at this computer can leave the operator screen, and no paired browser can become engineer.",
    "access.password.saved": "Engineer password set",
    "access.password.changed": "Engineer password changed",
    "access.password.removed": "Engineer password removed",
    "access.tries": "Too many wrong tries. Wait a little, then try again.",
    "access.password.wrongCurrent": "The current password is wrong.",
    "access.password.problem.short": "Use at least {min} characters.",
    "access.password.problem.long": "Use at most {max} characters.",
    "access.password.problem.different": "The two passwords are not the same.",
    "access.password.note":
      "The password belongs to this computer, not to a project. It keeps people out of the interface; it does not protect the files on the disk. Forgotten: delete the file access.json in the app's data folder (About shows where).",

    // ── leaving the operator screen ──
    "access.unlock.title": "Engineer",
    "access.unlock.body": "Enter the engineer password to leave the operator screen.",
    "access.unlock.label": "Engineer password",
    "access.unlock.defaultHint": "Default password {hint}",
    "access.unlock.wrong": "That is not the engineer password.",
    "access.unlock.forgot":
      "Forgotten? On the computer that runs the app, quit it, delete the file access.json in {path} and start it again: it then has no password.",
    "access.unlock.go": "Unlock",
    "access.unlock.noPassword.title": "No engineer password yet",
    "access.unlock.noPassword.body":
      "This browser can run the operator screen only. To work as engineer from here, set an engineer password at the computer that runs the app: Settings → Access.",

    // ── the remote door ──
    "access.door": "Remote access",
    "access.door.enable": "Open the app in a browser on this network",
    "access.door.enable.hint":
      "A phone or laptop on the same network opens the operator screen after it was paired with a code.",
    "access.door.atComputer": "Turned on and off only at the computer that runs the app.",
    "access.door.headless": "The app runs without a window: a browser is its only way in, so remote access stays on.",
    "access.door.status": "Status",
    "access.door.status.off": "Off",
    "access.door.status.starting": "Turning on…",
    "access.door.status.running": "On",
    "access.door.status.error": "Could not turn on: {error}",
    "access.door.port": "Port",
    "access.door.port.hint": "The number at the end of the address. Change it only if another program uses it.",
    "access.door.urls": "Address",
    "access.door.urls.hint": "Type one of these into the browser of the phone or laptop.",
    "access.door.urls.copy": "Copy the address",
    "access.door.urls.none": "This computer is on no network.",
    "access.door.off": "Remote access is off: no browser can reach the app.",
    "access.door.warning":
      "The connection is not encrypted. Use remote access only on a network you trust (the cell's own network), never on a public one.",
    "access.door.limits":
      "A paired browser is an operator: Run, Stop, Home, choose the product, change the allowed values, leave a fault. With the engineer password it is an engineer for 8 hours. Never through a browser: file dialogs, updates, the AI-control and line-control switches, this door's own switch. A device with extra rights can also do what they name.",
    "access.door.confirm.title": "Turn on remote access?",
    "access.door.confirm.body":
      "Every browser that was paired with this app can then run and stop the cell from anywhere on this network. Someone must be able to see the cell before they press Run.",
    "access.door.confirm.plugin": "{name} asks for this so that a phone can reach the app.",
    "access.door.confirm.yes": "Turn it on",

    // ── pairing ──
    "access.pairing": "Pair a browser",
    "access.pairing.hint": "Scan the code with the phone's camera, or open the address in its browser and type the digits. A code works once.",
    "access.pairing.start": "Show a code",
    "access.pairing.scan": "Point the phone's camera at the picture and open the link. The phone must be on this network, not on mobile data.",
    "access.pairing.qr": "QR code that opens {url} and pairs",
    "access.pairing.net": "The page does not open? Try another address",
    "access.pairing.left": "valid for {time}",
    "access.devices": "Paired browsers",
    "access.devices.none": "No browser is paired.",
    "access.devices.this": "this browser",
    "access.devices.paired": "paired {when}",
    "access.devices.seen": "last seen {when}",
    "access.devices.neverSeen": "not seen since",
    "access.devices.remove": "Unpair {name}",
    "access.devices.remove.title": "Unpair this browser?",
    "access.devices.remove.body": "{name} cannot reach the app any more until it is paired again with a new code.",
    "access.devices.remove.yes": "Unpair",
    "access.rights": "Extra rights: {list}",
    "access.rights.none": "Extra rights: none",
    "access.rights.change": "Rights of {name}",
    "access.rights.body":
      "An operator's browser needs none of these. They let an Elbot pendant do more without the engineer password; it shows a new right after it connects again.",
    "access.rights.other":
      "{name} has extra rights now. Only one device at a time may have them: take them from it, or unpair it, first.",
    "access.rights.jog": "Jog",
    "access.rights.jog.hint": "The other rights need this one.",
    "access.rights.outputs": "Outputs",
    "access.rights.motors": "Motors on and release",
    "access.rights.teach": "Save points P1 to P16",
    "access.rights.link": "Connect and disconnect the Elbot",
    "access.rights.programs": "Dry run, run and finish programs",
    "access.rights.warning":
      "Whoever holds this device can then move the robot without a password. Give rights only to a pendant that stays at the cell.",
    "access.when.now": "just now",
    "access.when.minutes": "{n} min ago",
    "access.when.hours": "{n} h ago",
    "access.when.days": "{n} days ago",
    "access.when.days.one": "{n} day ago",

    // ── the pairing screen (in the browser) ──
    "access.pair.title": "Pair this browser",
    "access.pair.body":
      "At the computer that runs the app, open Settings → Access and choose “Show a code”. Type the six digits here, or scan the picture shown there.",
    "access.pair.code": "Code",
    "access.pair.name": "Name of this device",
    "access.pair.go": "Pair",
    "access.pair.pairing": "Pairing…",
    "access.pair.wrong": "That is not the code shown at the app. Ask for a new one.",
    "access.pair.full": "Too many browsers are paired. Remove one in the app, under Settings → Access.",
    "access.pair.hint": "Pairing is done once. This browser then opens the operator screen.",
    "access.pair.keypad": "Number keys",
    "access.pair.back": "Delete the last digit",
    "access.pair.clear": "Clear",

    // ── the connection to the app is lost (a paired browser) ──
    "access.offline.title": "No connection to the app.",
    "access.offline.body": "What you see may be out of date, and the buttons do nothing. Trying again…",

    // ── the old PIN (operator setup) ──
    "access.pin.title": "Leaving the operator screen",
    "access.pin.now": "Leaving the operator screen asks for the engineer password. Set it in Settings → Access.",
    "access.pin.open": "Open Settings → Access",
    "access.pin.old":
      "This project still has a PIN from an earlier version. It is asked only while no engineer password is set.",
    "access.pin.remove": "Remove the old PIN",
    "access.pin.removed": "Old PIN removed",
  },
  vi: {
    "access.intro":
      "Ai được làm gì. Người vận hành chạy cell từ màn hình vận hành. Kỹ sư cài đặt và lập trình cell.",

    // ── the engineer password ──
    "access.password": "Mật khẩu kỹ sư",
    "access.password.state": "Mật khẩu",
    "access.password.set": "Đã đặt",
    "access.password.unset": "Chưa đặt",
    "access.password.set.hint": "Thoát màn hình vận hành sẽ hỏi mật khẩu này, ở đây và trên trình duyệt đã ghép đôi.",
    "access.password.unset.hint":
      "Ai ngồi ở máy tính này cũng thoát được màn hình vận hành. Trình duyệt đã ghép đôi chỉ là người vận hành.",
    "access.password.current": "Mật khẩu hiện tại",
    "access.password.choose": "Mật khẩu",
    "access.password.new": "Mật khẩu mới",
    "access.password.again": "Nhập lại",
    "access.password.save": "Đặt mật khẩu",
    "access.password.change": "Đổi mật khẩu",
    "access.password.remove": "Bỏ mật khẩu",
    "access.password.remove.body":
      "Không có mật khẩu thì ai ngồi ở máy tính này cũng thoát được màn hình vận hành, và không trình duyệt đã ghép đôi nào trở thành kỹ sư được.",
    "access.password.saved": "Đã đặt mật khẩu kỹ sư",
    "access.password.changed": "Đã đổi mật khẩu kỹ sư",
    "access.password.removed": "Đã bỏ mật khẩu kỹ sư",
    "access.tries": "Nhập sai quá nhiều lần. Hãy chờ một lát rồi thử lại.",
    "access.password.wrongCurrent": "Mật khẩu hiện tại không đúng.",
    "access.password.problem.short": "Dùng ít nhất {min} ký tự.",
    "access.password.problem.long": "Dùng nhiều nhất {max} ký tự.",
    "access.password.problem.different": "Hai lần nhập không giống nhau.",
    "access.password.note":
      "Mật khẩu thuộc về máy tính này, không thuộc về dự án. Nó chặn người khác dùng giao diện; nó không bảo vệ tệp trên ổ đĩa. Quên mật khẩu: xoá tệp access.json trong thư mục dữ liệu của phần mềm (mục Giới thiệu cho biết ở đâu).",

    // ── leaving the operator screen ──
    "access.unlock.title": "Kỹ sư",
    "access.unlock.body": "Nhập mật khẩu kỹ sư để thoát màn hình vận hành.",
    "access.unlock.label": "Mật khẩu kỹ sư",
    "access.unlock.defaultHint": "Mật khẩu mặc định {hint}",
    "access.unlock.wrong": "Không đúng mật khẩu kỹ sư.",
    "access.unlock.forgot":
      "Quên mật khẩu? Trên máy tính chạy phần mềm, hãy thoát phần mềm, xoá tệp access.json trong {path} rồi mở lại: khi đó sẽ không còn mật khẩu.",
    "access.unlock.go": "Mở khoá",
    "access.unlock.noPassword.title": "Chưa có mật khẩu kỹ sư",
    "access.unlock.noPassword.body":
      "Trình duyệt này chỉ dùng được màn hình vận hành. Muốn làm việc như kỹ sư từ đây, hãy đặt mật khẩu kỹ sư tại máy tính chạy phần mềm: Cài đặt → Quyền truy cập.",

    // ── the remote door ──
    "access.door": "Truy cập từ xa",
    "access.door.enable": "Mở phần mềm trong trình duyệt trên mạng này",
    "access.door.enable.hint":
      "Điện thoại hoặc laptop cùng mạng mở được màn hình vận hành sau khi ghép đôi bằng một mã.",
    "access.door.atComputer": "Chỉ bật và tắt được tại máy tính chạy phần mềm.",
    "access.door.headless": "Phần mềm đang chạy không có cửa sổ: trình duyệt là cách duy nhất để dùng nó, nên truy cập từ xa luôn bật.",
    "access.door.status": "Trạng thái",
    "access.door.status.off": "Tắt",
    "access.door.status.starting": "Đang bật…",
    "access.door.status.running": "Đang bật",
    "access.door.status.error": "Không bật được: {error}",
    "access.door.port": "Cổng",
    "access.door.port.hint": "Con số ở cuối địa chỉ. Chỉ đổi khi chương trình khác đang dùng số này.",
    "access.door.urls": "Địa chỉ",
    "access.door.urls.hint": "Gõ một trong các địa chỉ này vào trình duyệt của điện thoại hoặc laptop.",
    "access.door.urls.copy": "Chép địa chỉ",
    "access.door.urls.none": "Máy tính này không nối mạng nào.",
    "access.door.off": "Truy cập từ xa đang tắt: không trình duyệt nào vào được phần mềm.",
    "access.door.warning":
      "Kết nối không được mã hoá. Chỉ dùng truy cập từ xa trên mạng bạn tin tưởng (mạng riêng của cell), không bao giờ trên mạng công cộng.",
    "access.door.limits":
      "Trình duyệt đã ghép đôi là người vận hành: Chạy, Dừng, Về gốc, chọn sản phẩm, đổi các giá trị cho phép, thoát lỗi. Có mật khẩu kỹ sư thì nó là kỹ sư trong 8 giờ. Không bao giờ làm được qua trình duyệt: hộp chọn tệp, cập nhật, các công tắc điều khiển bằng AI và dây chuyền, công tắc của chính cửa này. Thiết bị có quyền thêm còn làm được những việc nêu trong quyền đó.",
    "access.door.confirm.title": "Bật truy cập từ xa?",
    "access.door.confirm.body":
      "Mọi trình duyệt đã ghép đôi với phần mềm này sẽ chạy và dừng được cell từ bất kỳ đâu trên mạng này. Phải có người nhìn thấy cell trước khi bấm Chạy.",
    "access.door.confirm.plugin": "{name} cần mở cửa này để điện thoại vào được phần mềm.",
    "access.door.confirm.yes": "Bật",

    // ── pairing ──
    "access.pairing": "Ghép đôi một trình duyệt",
    "access.pairing.hint": "Quét mã bằng camera điện thoại, hoặc mở địa chỉ trong trình duyệt rồi gõ các chữ số. Mỗi mã chỉ dùng một lần.",
    "access.pairing.start": "Hiện mã",
    "access.pairing.scan": "Hướng camera điện thoại vào hình rồi mở đường dẫn hiện ra. Điện thoại phải dùng mạng này, không dùng dữ liệu di động.",
    "access.pairing.qr": "Mã QR mở {url} và ghép đôi",
    "access.pairing.net": "Không mở được trang? Thử địa chỉ khác",
    "access.pairing.left": "còn hiệu lực {time}",
    "access.devices": "Trình duyệt đã ghép đôi",
    "access.devices.none": "Chưa có trình duyệt nào được ghép đôi.",
    "access.devices.this": "trình duyệt này",
    "access.devices.paired": "ghép đôi {when}",
    "access.devices.seen": "thấy lần cuối {when}",
    "access.devices.neverSeen": "chưa thấy lại",
    "access.devices.remove": "Huỷ ghép đôi {name}",
    "access.devices.remove.title": "Huỷ ghép đôi trình duyệt này?",
    "access.devices.remove.body": "{name} sẽ không vào được phần mềm nữa cho đến khi ghép đôi lại bằng mã mới.",
    "access.devices.remove.yes": "Huỷ ghép đôi",
    "access.rights": "Quyền thêm: {list}",
    "access.rights.none": "Quyền thêm: không có",
    "access.rights.change": "Quyền của {name}",
    "access.rights.body":
      "Trình duyệt của người vận hành không cần các quyền này. Chúng cho tay điều khiển Elbot làm thêm mà không cần mật khẩu kỹ sư; nó hiện quyền mới sau khi kết nối lại.",
    "access.rights.other":
      "{name} đang có quyền thêm. Mỗi lúc chỉ một thiết bị được có: hãy tắt quyền của nó, hoặc huỷ ghép đôi nó trước.",
    "access.rights.jog": "Jog",
    "access.rights.jog.hint": "Các quyền khác cần quyền này.",
    "access.rights.outputs": "Ngõ ra",
    "access.rights.motors": "Bật và nhả động cơ",
    "access.rights.teach": "Lưu điểm P1 đến P16",
    "access.rights.link": "Kết nối và ngắt kết nối Elbot",
    "access.rights.programs": "Chạy thử, chạy và kết thúc chương trình",
    "access.rights.warning":
      "Khi đó ai cầm thiết bị này cũng di chuyển được robot mà không cần mật khẩu. Chỉ cấp quyền cho tay điều khiển luôn ở tại cell.",
    "access.when.now": "vừa xong",
    "access.when.minutes": "{n} phút trước",
    "access.when.hours": "{n} giờ trước",
    "access.when.days": "{n} ngày trước",
    "access.when.days.one": "{n} ngày trước",

    // ── the pairing screen (in the browser) ──
    "access.pair.title": "Ghép đôi trình duyệt này",
    "access.pair.body":
      "Tại máy tính chạy phần mềm, mở Cài đặt → Quyền truy cập và chọn “Hiện mã”. Gõ sáu chữ số vào đây, hoặc quét hình hiện ở đó.",
    "access.pair.code": "Mã",
    "access.pair.name": "Tên thiết bị này",
    "access.pair.go": "Ghép đôi",
    "access.pair.pairing": "Đang ghép đôi…",
    "access.pair.wrong": "Không đúng mã hiện ở phần mềm. Hãy xin mã mới.",
    "access.pair.full": "Đã ghép đôi quá nhiều trình duyệt. Hãy gỡ bớt một trình duyệt trong app, ở Cài đặt → Quyền truy cập.",
    "access.pair.hint": "Chỉ cần ghép đôi một lần. Sau đó trình duyệt này mở màn hình vận hành.",
    "access.pair.keypad": "Bàn phím số",
    "access.pair.back": "Xoá chữ số cuối",
    "access.pair.clear": "Xoá hết",

    // ── the connection to the app is lost (a paired browser) ──
    "access.offline.title": "Mất kết nối với ứng dụng.",
    "access.offline.body": "Những gì đang hiển thị có thể đã cũ và các nút không có tác dụng. Đang thử lại…",

    // ── the old PIN (operator setup) ──
    "access.pin.title": "Thoát màn hình vận hành",
    "access.pin.now": "Thoát màn hình vận hành sẽ hỏi mật khẩu kỹ sư. Đặt mật khẩu ở Cài đặt → Quyền truy cập.",
    "access.pin.open": "Mở Cài đặt → Quyền truy cập",
    "access.pin.old":
      "Dự án này còn mã PIN từ phiên bản trước. Mã chỉ được hỏi khi chưa đặt mật khẩu kỹ sư.",
    "access.pin.remove": "Bỏ mã PIN cũ",
    "access.pin.removed": "Đã bỏ mã PIN cũ",
  },
};
