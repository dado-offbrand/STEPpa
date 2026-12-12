import socket
import time

raw_ip = input("Enter handheld IP [default: handtop.local]: ").strip()
target_host = raw_ip if raw_ip else "handtop.local"
handheld_ip = socket.gethostbyname(target_host)
print(f"Resolved {target_host} -> {handheld_ip}")

sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
sock.bind(("0.0.0.0", 9000))
sock.setblocking(False)

last_send = 0.0
try:
    while True:
        # 1. Receive 50Hz control packets from steppa_ui
        try:
            data, addr = sock.recvfrom(1024)
            print(f"From {addr[0]}:{addr[1]} -> {data.decode()}")
        except BlockingIOError:
            pass

        # 2. Send telemetry every 0.2s so steppa_ui locks onto this laptop's IP
        if time.time() - last_send >= 0.2:
            last_send = time.time()
            msg = b"FWD:0.15,SIDE:-0.05,HGT:0.220,ROT:0.000,VOLT:24.2,AMP:1.5"
            sock.sendto(msg, (handheld_ip, 9001))

        time.sleep(0.005)
except KeyboardInterrupt:
    print("\nStopped.")