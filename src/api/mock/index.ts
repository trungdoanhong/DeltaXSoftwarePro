// In-browser mock backend, assembled from its slices. OWNER: lead (contract).
import type { Api } from "../commands";
import { accessMock } from "./access";
import { devicesMock } from "./devices";
import { lineMock } from "./line";
import { operatorMock } from "./operator";
import { phoneMock } from "./phone";
import { pluginsMock } from "./plugins";
import { productionMock } from "./production";
import { programsMock } from "./programs";
import { projectMock } from "./project";
import { subscribe } from "./state";
import { visionMock } from "./vision";

export const mockApi: Api = {
  waitUntilReady: async () => {},
  subscribeEvents: async (onBatch) => subscribe(onBatch),
  ...accessMock,
  ...projectMock,
  ...devicesMock,
  ...programsMock,
  ...visionMock,
  ...operatorMock,
  ...productionMock,
  ...lineMock,
  ...pluginsMock,
  ...phoneMock,
};
