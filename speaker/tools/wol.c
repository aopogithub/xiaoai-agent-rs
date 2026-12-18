// wol: Wake-on-LAN magic packet sender
// usage: wol <MAC> [broadcast-ip] [port]
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <arpa/inet.h>
#include <sys/socket.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: wol <MAC> [broadcast-ip] [port]\n");
        return 1;
    }
    unsigned char mac[6];
    if (sscanf(argv[1], "%hhx:%hhx:%hhx:%hhx:%hhx:%hhx",
               &mac[0], &mac[1], &mac[2], &mac[3], &mac[4], &mac[5]) != 6 &&
        sscanf(argv[1], "%hhx-%hhx-%hhx-%hhx-%hhx-%hhx",
               &mac[0], &mac[1], &mac[2], &mac[3], &mac[4], &mac[5]) != 6) {
        fprintf(stderr, "bad MAC: %s\n", argv[1]);
        return 1;
    }
    const char *bcast = argc > 2 ? argv[2] : "255.255.255.255";
    int port = argc > 3 ? atoi(argv[3]) : 9;

    unsigned char packet[102];
    memset(packet, 0xFF, 6);
    for (int i = 0; i < 16; i++)
        memcpy(packet + 6 + i * 6, mac, 6);

    int fd = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd < 0) { perror("socket"); return 1; }
    int on = 1;
    setsockopt(fd, SOL_SOCKET, SO_BROADCAST, &on, sizeof(on));

    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    if (inet_pton(AF_INET, bcast, &addr.sin_addr) != 1) {
        fprintf(stderr, "bad broadcast ip: %s\n", bcast);
        return 1;
    }
    for (int i = 0; i < 3; i++) {
        if (sendto(fd, packet, sizeof(packet), 0,
                   (struct sockaddr *)&addr, sizeof(addr)) < 0) {
            perror("sendto");
            return 1;
        }
        usleep(100000);
    }
    close(fd);
    printf("magic packet sent to %s via %s:%d\n", argv[1], bcast, port);
    return 0;
}
