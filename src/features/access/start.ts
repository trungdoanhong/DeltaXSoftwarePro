// Starting the interface: a browser at the remote door pairs first, then everything loads.
// OWNER: ui-access.
import { remoteSession } from "../../api";
import { bootstrap } from "../../store/eventLoop";
import { useAccess } from "./accessStore";

export async function start() {
  if (remoteSession) {
    remoteSession.onLink((connected) => useAccess.setState({ offline: !connected }));
    const hello = await remoteSession.hello();
    if (hello.directOperator) return bootstrap({ directOperator: true });
    if (!hello.paired) {
      useAccess.setState({ needsPairing: true });
      return;
    }
  }
  await bootstrap();
}

/** After pairing: load the interface. */
export async function startPaired() {
  useAccess.setState({ needsPairing: false });
  await bootstrap();
}
