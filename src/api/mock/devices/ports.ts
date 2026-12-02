// Fake serial ports of the mock backend and what is "plugged into" each of them.
import type { PortInfo } from "../../types";

export interface MockPort {
  info: PortInfo;
  /** Profile id of the device that answers the handshake; null = nothing answers. */
  answers: string | null;
  /** Another program holds the port. */
  busy: boolean;
}

function usb(name: string, label: string, product: string, serial: string, manufacturer: string): PortInfo {
  return {
    name,
    label,
    kind: "usb",
    vid: 0x1a86,
    pid: 0x7523,
    serialNumber: serial,
    manufacturer,
    product,
  };
}

/** Two ports at start: a Delta X 3, and a serial adapter nothing answers on. */
export const mockPorts: MockPort[] = [
  {
    info: usb("/dev/cu.usbserial-1420", "USB Serial (CH340)", "USB-SERIAL CH340", "DX3-0002-0001", "QinHeng Electronics"),
    answers: "delta-x-3",
    busy: false,
  },
  {
    info: usb("/dev/cu.usbserial-A50285BI", "USB Serial (FT232R)", "FT232R USB UART", "A50285BI", "FTDI"),
    answers: null,
    busy: false,
  },
];

let plugged = 0;

/** Dev helper: a new port appears. `what` is a profile id, "busy" or "silent". */
export function plugPort(what: string): MockPort {
  plugged += 1;
  const name = `/dev/cu.usbmodem${14200 + plugged}`;
  const port: MockPort = {
    info: usb(name, "USB Serial", "USB Serial Device", `MOCK-${plugged}`, "Delta X Robotics"),
    answers: what === "busy" || what === "silent" ? null : what,
    busy: what === "busy",
  };
  mockPorts.push(port);
  return port;
}

/** Dev helper: a port disappears (the last one when no name is given). */
export function unplugPort(name?: string): MockPort | undefined {
  const index = name ? mockPorts.findIndex((p) => p.info.name === name) : mockPorts.length - 1;
  if (index < 0) return undefined;
  return mockPorts.splice(index, 1)[0];
}

export function findPort(name: string): MockPort | undefined {
  return mockPorts.find((p) => p.info.name === name);
}
