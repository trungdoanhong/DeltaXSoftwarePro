// Starting the interface: a browser at the remote door pairs first, then everything loads.
// OWNER: ui-access.
import { remoteSession } from "../../api";
import { bootstrap } from "../../store/eventLoop";
import { useAccess } from "./accessStore";
import { withoutPairing } from "./model";

/** A link that was scanned has done its work: only the plain address stays. */
const cleanAddress = () => history.replaceState(history.state, "", withoutPairing(location.href));

export async function start() {
  if (remoteSession) {
    remoteSession.onLink((connected) => useAccess.setState({ offline: !connected }));
    const hello = await remoteSession.hello();
    if (hello.directOperator) return bootstrap({ directOperator: true });
    if (!hello.paired) {
      useAccess.setState({ needsPairing: true });
      return;
    }
    cleanAddress();
  }
  await bootstrap();
}

/** After pairing: load the interface. */
export async function startPaired() {
  cleanAddress();
  useAccess.setState({ needsPairing: false });
  await bootstrap();
}
