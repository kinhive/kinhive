import fastify from "fastify";
import WebTorrent from "webtorrent";
const client = new WebTorrent();
console.log(`In dir: '${import.meta.dirname}'`);
client.seed("./seed-me.txt", (torrent) => {
    console.log(`Client is seeding ${torrent.magnetURI}`);
});
client.on("error", (err) => {
    console.error(`ERROR: ${typeof err === "string" ? err : err.message}`);
});
const server = fastify();
server.get("/ping", async (request, reply) => {
    return "pong\n";
});
server.listen({ port: 8080 }, (err, address) => {
    if (err) {
        console.error(err);
        process.exit(1);
    }
    console.log(`Server listening at ${address}`);
});
