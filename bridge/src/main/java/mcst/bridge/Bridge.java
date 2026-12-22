package mcst.bridge;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.BufferedReader;
import java.io.DataOutputStream;
import java.io.InputStreamReader;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import net.minecraft.server.MinecraftServer;
import net.neoforged.fml.ModList;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.server.ServerAboutToStartEvent;

/**
 * Puente de MC Server Tool. Solo actúa si el servidor arranca con -Dmcst.bridge.port=N (0: puerto libre).
 * Entonces, antes de cargar el mundo (los registros ya están listos), escucha en 127.0.0.1 y atiende
 * peticiones de una línea JSON. La respuesta es otra línea JSON y, si lleva "bytes", esos bytes detrás.
 * "quit" cierra el proceso sin cargar ni guardar ningún mundo.
 */
@Mod("mcstbridge")
public final class Bridge {
    public Bridge() {
        String port = System.getProperty("mcst.bridge.port");
        if (port == null) {
            return;
        }
        NeoForge.EVENT_BUS.addListener(ServerAboutToStartEvent.class, e -> serve(e.getServer(), Integer.parseInt(port)));
    }

    private static void serve(MinecraftServer server, int port) {
        // el hilo del servidor se queda aquí: un apagado normal esperaría por él para siempre
        Runtime.getRuntime().addShutdownHook(new Thread(() -> Runtime.getRuntime().halt(0)));
        Handler handler = ModList.get().isLoaded("reterraforged") ? new RtfService(server) : null;
        try (ServerSocket socket = new ServerSocket(port, 1, InetAddress.getByName("127.0.0.1"))) {
            // la app lee esta línea de la consola para saber a dónde conectarse
            // a la salida real (System.out puede ir al registro del juego, que la app silencia)
            java.io.PrintStream raw = new java.io.PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), true, StandardCharsets.UTF_8);
            raw.println("MCST-BRIDGE-READY " + socket.getLocalPort() + (handler == null ? " no-rtf" : ""));
            // una sola conexión: la de la app. Si no llega en 5 min o se corta, el proceso se cierra
            socket.setSoTimeout(300_000);
            {
                try (Socket client = socket.accept()) {
                    BufferedReader in = new BufferedReader(new InputStreamReader(client.getInputStream(), StandardCharsets.UTF_8));
                    DataOutputStream out = new DataOutputStream(client.getOutputStream());
                    String line;
                    while ((line = in.readLine()) != null) {
                        JsonObject req = JsonParser.parseString(line).getAsJsonObject();
                        String op = req.get("op").getAsString();
                        if (op.equals("quit")) {
                            reply(out, ok(), null);
                            Runtime.getRuntime().halt(0);
                        }
                        Reply r;
                        try {
                            if (handler == null) {
                                throw new IllegalStateException("ReTerraForged no está instalado en este servidor");
                            }
                            r = handler.handle(op, req);
                        } catch (Throwable t) {
                            JsonObject err = new JsonObject();
                            err.addProperty("ok", false);
                            StringBuilder sb = new StringBuilder(t.toString());
                            StackTraceElement[] st = t.getStackTrace();
                            for (int k = 0; k < Math.min(st.length, 12); k++) {
                                sb.append("\n  at ").append(st[k]);
                            }
                            err.addProperty("error", sb.toString());
                            t.printStackTrace();
                            r = new Reply(err, null);
                        }
                        reply(out, r.head(), r.bytes());
                    }
                } catch (Exception e) {
                    e.printStackTrace();
                }
                Runtime.getRuntime().halt(0);
            }
        } catch (Exception e) {
            e.printStackTrace();
            Runtime.getRuntime().halt(3);
        }
    }

    static JsonObject ok() {
        JsonObject o = new JsonObject();
        o.addProperty("ok", true);
        return o;
    }

    private static void reply(DataOutputStream out, JsonObject head, byte[] bytes) throws Exception {
        if (bytes != null) {
            head.addProperty("bytes", bytes.length);
        }
        out.write((head + "\n").getBytes(StandardCharsets.UTF_8));
        if (bytes != null) {
            out.write(bytes);
        }
        out.flush();
    }

    record Reply(JsonObject head, byte[] bytes) {}

    interface Handler {
        Reply handle(String op, JsonObject req) throws Exception;
    }
}
