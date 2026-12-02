// In-browser mock backend, assembled from three slices. OWNER: lead (contract).
import type { Api } from "../commands";
import { devicesMock } from "./devices";
import { programsMock } from "./programs";
import { projectMock } from "./project";
import { subscribe } from "./state";

export const mockApi: Api = {
  waitUntilReady: async () => {},
  subscribeEvents: async (onBatch) => subscribe(onBatch),
  ...projectMock,
  ...devicesMock,
  ...programsMock,
};
