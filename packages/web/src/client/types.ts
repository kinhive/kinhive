export type ShareCapability = 'Read' | 'Write';

export interface ShareItem {
  id: string;
  name: string | null;
  createdAt: string | null;
  rootPath: string | null;
  capability: ShareCapability;
}

export interface NodeInfo {
  nodeId: string;
  nodeAddr: {
    nodeId: string;
    relayUrl: string | null;
    addresses: string[] | null;
  };
}
