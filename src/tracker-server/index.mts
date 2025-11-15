// @ts-expect-error no types
import { Server } from "bittorrent-tracker";

const trackerServer = new Server({
    udp: true, // enable udp server? [default=true]
    http: true, // enable http server? [default=true]
    ws: true, // enable websocket server? [default=true]
    stats: false, // enable web-based statistics? [default=true]
    trustProxy: false, // enable trusting x-forwarded-for header for remote IP [default=false]
    filter: (
        infoHash: string,
        _params: unknown,
        cb: (err: Error | null) => void,
    ) => {
        // Blacklist/whitelist function for allowing/disallowing torrents. If this option is
        // omitted, all torrents are allowed. It is possible to interface with a database or
        // external system before deciding to allow/deny, because this function is async.

        // It is possible to block by peer id (whitelisting torrent clients) or by secret
        // key (private trackers). Full access to the original HTTP/UDP request parameters
        // are available in `params`.

        // This example only allows one torrent.

        cb(null);

        // If the callback is passed an `Error` object, the torrent will be disallowed
        // and the error's `message` property will be given as the reason.
        // cb(new Error("disallowed torrent"));
    },
});

trackerServer.on("error", (err: Error) => {
    // fatal server error!
    console.log(err.message);
});

trackerServer.on("warning", (err: Error) => {
    // client sent bad data. probably not a problem, just a buggy client.
    console.log(err.message);
});

trackerServer.on("listening", () => {
    // fired when all requested servers are listening

    console.log(`WebSocket tracker is listening.`);
});



// listen for individual tracker messages from peers:

trackerServer.on("start", (addr: string) => {
    console.log("got start message from " + addr);
});

trackerServer.on("complete", (addr: string) => {});
trackerServer.on("update", (addr: string) => {});
trackerServer.on("stop", (addr: string) => {});

export { trackerServer };
