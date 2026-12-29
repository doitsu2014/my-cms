// A TCP relay that passes client bytes on at a fixed rate, so the proxy behind it sees a slow client.
import net from 'node:net';

/** A late timer may catch up by this much, so timer delays do not lower the rate. */
const CATCH_UP_MS = 100;

export function startSlowRelay({ port, targetPort, bytesPerSecond }) {
  // One clock for all connections: they share the slow line.
  let freeAt = 0;

  const server = net.createServer((client) => {
    const proxy = net.connect(targetPort, '127.0.0.1');
    client.on('data', (chunk) => {
      const now = Date.now();
      freeAt = Math.max(freeAt, now - CATCH_UP_MS) + (chunk.length / bytesPerSecond) * 1000;
      client.pause();
      setTimeout(() => {
        proxy.write(chunk);
        client.resume();
      }, Math.max(0, freeAt - now));
    });
    client.on('end', () => setTimeout(() => proxy.end(), Math.max(0, freeAt - Date.now())));
    proxy.pipe(client);
    // Either side going away ends both, as on a real line.
    for (const [side, other] of [[client, proxy], [proxy, client]]) {
      side.on('error', () => other.destroy());
      side.on('close', () => other.destroySoon());
    }
  });

  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve(server));
  });
}
