export interface TorrentItem {
  infoHash: string;
  name?: string;
  magnetURI?: string;
  complete: number;
  incomplete: number;
  downloaded?: number;
  uploaded?: number;
  ratio?: number;
  numPeers?: number;
}

export interface TorrentFile {
  path: string;
  name: string;
  length: number;
}

export interface TorrentDetails {
  infoHash: string;
  name: string;
  magnetURI: string;
  files: TorrentFile[];
  downloaded: number;
  uploaded: number;
  ratio: number;
  numPeers: number;
}

export interface FileTreeNode {
  name: string;
  path: string;
  size?: number;
  children?: FileTreeNode[];
  isDirectory: boolean;
}
