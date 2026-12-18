# tools

音箱端静态二进制小工具，部署在音箱 /data/tools/。

- wol.c — Wake-on-LAN 发包：wol <MAC> [广播地址] [端口]
  编译：aarch64-linux-gnu-gcc -O2 -fno-builtin -nostdlib -static -o wol wol.c && aarch64-linux-gnu-strip wol
