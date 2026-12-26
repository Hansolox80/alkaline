//! Relative strength of graphics cards and processors in games.
//!
//! Approximate indexes, built from public comparisons and checked by the tests against published rankings: on the GPU,
//! 100 = 12 GB RTX 3060; on the CPU, 100 = Ryzen 5 5600. The second number of the GPUs is the typical video memory, in
//! GB; zero means integrated graphics, which use the PC's RAM.

pub const GPUS: &[(&str, f32, f32)] = &[
    ("GeForce RTX 5090", 446.0, 32.0),
    ("GeForce RTX 5080", 327.0, 16.0),
    ("GeForce RTX 5070 Ti", 293.0, 16.0),
    ("GeForce RTX 5070", 235.0, 12.0),
    ("GeForce RTX 5060 Ti", 170.0, 16.0),
    ("GeForce RTX 5060", 145.0, 8.0),
    ("GeForce RTX 5050", 109.0, 8.0),
    ("GeForce RTX 4090", 372.0, 24.0),
    ("GeForce RTX 4080 SUPER", 298.0, 16.0),
    ("GeForce RTX 4080", 291.0, 16.0),
    ("GeForce RTX 4070 Ti SUPER", 255.0, 16.0),
    ("GeForce RTX 4070 Ti", 235.0, 12.0),
    ("GeForce RTX 4070 SUPER", 219.0, 12.0),
    ("GeForce RTX 4070", 186.0, 12.0),
    ("GeForce RTX 4060 Ti", 143.0, 8.0),
    ("GeForce RTX 4060", 116.0, 8.0),
    ("GeForce RTX 3090 Ti", 252.0, 24.0),
    ("GeForce RTX 3090", 228.0, 24.0),
    ("GeForce RTX 3080 Ti", 221.0, 12.0),
    ("GeForce RTX 3080 12GB", 204.0, 12.0),
    ("GeForce RTX 3080", 194.0, 10.0),
    ("GeForce RTX 3070 Ti", 156.0, 8.0),
    ("GeForce RTX 3070", 146.0, 8.0),
    ("GeForce RTX 3060 Ti", 127.0, 8.0),
    ("GeForce RTX 3060", 100.0, 12.0),
    ("GeForce RTX 3060 8GB", 85.0, 8.0),
    ("GeForce RTX 3050", 72.0, 8.0),
    ("GeForce RTX 3050 6GB", 59.0, 6.0),
    ("GeForce RTX 2080 Ti", 152.0, 11.0),
    ("GeForce RTX 2080 SUPER", 131.0, 8.0),
    ("GeForce RTX 2080", 123.0, 8.0),
    ("GeForce RTX 2070 SUPER", 118.0, 8.0),
    ("GeForce RTX 2070", 105.0, 8.0),
    ("GeForce RTX 2060 SUPER", 101.0, 8.0),
    ("GeForce RTX 2060 12GB", 92.0, 12.0),
    ("GeForce RTX 2060", 88.0, 6.0),
    ("GeForce GTX 1660 Ti", 76.0, 6.0),
    ("GeForce GTX 1660 SUPER", 75.0, 6.0),
    ("GeForce GTX 1660", 66.0, 6.0),
    ("GeForce GTX 1650 SUPER", 60.0, 4.0),
    ("GeForce GTX 1650", 45.0, 4.0),
    ("GeForce GTX 1630", 29.0, 4.0),
    ("GeForce GTX 1080 Ti", 120.0, 11.0),
    ("GeForce GTX 1080", 93.0, 8.0),
    ("GeForce GTX 1070 Ti", 87.0, 8.0),
    ("GeForce GTX 1070", 77.0, 8.0),
    ("GeForce GTX 1060 6GB", 58.0, 6.0),
    ("GeForce GTX 1060 3GB", 52.0, 3.0),
    ("GeForce GTX 1060", 58.0, 6.0),
    ("GeForce GTX 1050 Ti", 34.0, 4.0),
    ("GeForce GTX 1050", 28.0, 2.0),
    ("GeForce GT 1030", 14.0, 2.0),
    ("GeForce GTX 980 Ti", 70.0, 6.0),
    ("GeForce GTX 980", 57.0, 4.0),
    ("GeForce GTX 970", 48.0, 4.0),
    ("GeForce GTX 960", 31.0, 2.0),
    ("GeForce GTX 950", 26.0, 2.0),
    ("GeForce GTX 750 Ti", 19.0, 2.0),
    ("GeForce RTX 5090 Laptop", 250.0, 24.0),
    ("GeForce RTX 5080 Laptop", 225.0, 16.0),
    ("GeForce RTX 5070 Ti Laptop", 188.0, 12.0),
    ("GeForce RTX 5070 Laptop", 146.0, 8.0),
    ("GeForce RTX 5060 Laptop", 133.0, 8.0),
    ("GeForce RTX 5050 Laptop", 103.0, 8.0),
    ("GeForce RTX 4090 Laptop", 222.0, 16.0),
    ("GeForce RTX 4080 Laptop", 190.0, 12.0),
    ("GeForce RTX 4070 Laptop", 137.0, 8.0),
    ("GeForce RTX 4060 Laptop", 115.0, 8.0),
    ("GeForce RTX 4050 Laptop", 96.0, 6.0),
    ("GeForce RTX 3080 Ti Laptop", 141.0, 16.0),
    ("GeForce RTX 3080 Laptop", 129.0, 8.0),
    ("GeForce RTX 3070 Ti Laptop", 119.0, 8.0),
    ("GeForce RTX 3070 Laptop", 110.0, 8.0),
    ("GeForce RTX 3060 Laptop", 90.0, 6.0),
    ("GeForce RTX 3050 Ti Laptop", 62.0, 4.0),
    ("GeForce RTX 3050 6GB Laptop", 60.0, 6.0),
    ("GeForce RTX 3050 Laptop", 56.0, 4.0),
    ("GeForce RTX 2080 SUPER Laptop", 111.0, 8.0),
    ("GeForce RTX 2080 Laptop", 106.0, 8.0),
    ("GeForce RTX 2070 SUPER Laptop", 97.0, 8.0),
    ("GeForce RTX 2070 Laptop", 88.0, 8.0),
    ("GeForce RTX 2060 Laptop", 75.0, 6.0),
    ("GeForce RTX 2050 Laptop", 45.0, 4.0),
    ("GeForce GTX 1660 Ti Laptop", 67.0, 6.0),
    ("GeForce GTX 1650 Ti Laptop", 49.0, 4.0),
    ("GeForce GTX 1650 Laptop", 42.0, 4.0),
    ("GeForce GTX 1080 Laptop", 87.0, 8.0),
    ("GeForce GTX 1070 Laptop", 73.0, 8.0),
    ("GeForce GTX 1060 Laptop", 54.0, 6.0),
    ("GeForce GTX 1050 Ti Laptop", 32.0, 4.0),
    ("GeForce GTX 1050 Laptop", 27.0, 4.0),
    ("GeForce MX570", 44.0, 2.0),
    ("GeForce MX550", 27.0, 2.0),
    ("GeForce MX450", 23.0, 2.0),
    ("GeForce MX350", 17.0, 2.0),
    ("GeForce MX330", 15.0, 2.0),
    ("GeForce MX250", 14.0, 2.0),
    ("GeForce MX150", 13.0, 2.0),
    ("Radeon RX 9070 XT", 286.0, 16.0),
    ("Radeon RX 9070", 253.0, 16.0),
    ("Radeon RX 9070 GRE", 212.0, 12.0),
    ("Radeon RX 9060 XT", 160.0, 16.0),
    ("Radeon RX 9060", 136.0, 8.0),
    ("Radeon RX 7900 XTX", 304.0, 24.0),
    ("Radeon RX 7900 XT", 262.0, 20.0),
    ("Radeon RX 7900 GRE", 224.0, 16.0),
    ("Radeon RX 7800 XT", 207.0, 16.0),
    ("Radeon RX 7700 XT", 177.0, 12.0),
    ("Radeon RX 7600 XT", 127.0, 16.0),
    ("Radeon RX 7600", 118.0, 8.0),
    ("Radeon RX 6950 XT", 232.0, 16.0),
    ("Radeon RX 6900 XT", 214.0, 16.0),
    ("Radeon RX 6800 XT", 197.0, 16.0),
    ("Radeon RX 6800", 171.0, 16.0),
    ("Radeon RX 6750 XT", 143.0, 12.0),
    ("Radeon RX 6700 XT", 136.0, 12.0),
    ("Radeon RX 6700", 121.0, 10.0),
    ("Radeon RX 6650 XT", 115.0, 8.0),
    ("Radeon RX 6600 XT", 112.0, 8.0),
    ("Radeon RX 6600", 95.0, 8.0),
    ("Radeon RX 6500 XT", 48.0, 4.0),
    ("Radeon RX 6400", 38.0, 4.0),
    ("Radeon RX 5700 XT", 113.0, 8.0),
    ("Radeon RX 5700", 101.0, 8.0),
    ("Radeon RX 5600 XT", 92.0, 6.0),
    ("Radeon RX 5500 XT", 59.0, 8.0),
    ("Radeon VII", 112.0, 16.0),
    ("Radeon RX Vega 64", 91.0, 8.0),
    ("Radeon RX Vega 56", 82.0, 8.0),
    ("Radeon RX 590", 62.0, 8.0),
    ("Radeon RX 580", 57.0, 8.0),
    ("Radeon RX 570", 49.0, 4.0),
    ("Radeon RX 560", 27.0, 4.0),
    ("Radeon RX 550", 16.0, 2.0),
    ("Radeon RX 480", 55.0, 8.0),
    ("Radeon RX 470", 47.0, 4.0),
    ("Radeon RX 460", 23.0, 2.0),
    ("Radeon RX 7600M XT", 115.0, 8.0),
    ("Radeon RX 7600S", 100.0, 8.0),
    ("Radeon RX 6800M", 128.0, 12.0),
    ("Radeon RX 6700M", 114.0, 10.0),
    ("Radeon RX 6600M", 93.0, 8.0),
    ("Radeon RX 6500M", 46.0, 4.0),
    ("Radeon RX 5600M", 80.0, 6.0),
    ("Radeon RX 5500M", 51.0, 4.0),
    ("Radeon 8060S", 92.0, 0.0),
    ("Radeon 8050S", 78.0, 0.0),
    ("Radeon 890M", 46.0, 0.0),
    ("Radeon 880M", 42.0, 0.0),
    ("Radeon 780M", 37.0, 0.0),
    ("Radeon 760M", 28.0, 0.0),
    ("Radeon 740M", 16.0, 0.0),
    ("Radeon 680M", 32.0, 0.0),
    ("Radeon 660M", 19.0, 0.0),
    ("Radeon 610M", 6.0, 0.0),
    ("Radeon Vega 11", 15.0, 0.0),
    ("Radeon Vega 8", 13.0, 0.0),
    ("Radeon Vega 7", 13.5, 0.0),
    ("Radeon Vega 6", 9.0, 0.0),
    ("Radeon Vega 3", 4.5, 0.0),
    ("Arc B580", 127.0, 12.0),
    ("Arc B570", 110.0, 10.0),
    ("Arc A770", 105.0, 16.0),
    ("Arc A750", 97.0, 8.0),
    ("Arc A580", 87.0, 8.0),
    ("Arc A380", 38.0, 6.0),
    ("Arc A310", 26.0, 4.0),
    ("Arc A770M", 90.0, 16.0),
    ("Arc A730M", 72.0, 12.0),
    ("Arc A550M", 50.0, 8.0),
    ("Arc A370M", 28.0, 4.0),
    ("Arc A350M", 22.0, 4.0),
    ("Arc 140V", 39.0, 0.0),
    ("Arc 130V", 34.0, 0.0),
    ("Arc 140T", 42.0, 0.0),
    ("Arc 130T", 36.0, 0.0),
    // "Intel(R) Arc(TM) Graphics", of the first generation Core Ultra.
    ("Arc Graphics", 32.0, 0.0),
    ("Iris Xe Graphics", 17.0, 0.0),
    ("Iris Plus Graphics", 9.0, 0.0),
    ("UHD Graphics 770", 8.0, 0.0),
    ("UHD Graphics 750", 7.0, 0.0),
    ("UHD Graphics 730", 5.5, 0.0),
    ("UHD Graphics 630", 5.0, 0.0),
    ("UHD Graphics 620", 4.5, 0.0),
    ("UHD Graphics 610", 3.0, 0.0),
    ("UHD Graphics", 7.0, 0.0),
    ("HD Graphics 630", 4.7, 0.0),
    ("HD Graphics 620", 4.2, 0.0),
    ("HD Graphics 530", 4.2, 0.0),
    ("HD Graphics 520", 3.6, 0.0),
];

pub const CPUS: &[(&str, f32)] = &[
    ("Ryzen 7 9850X3D", 189.0),
    ("Ryzen 9 9950X3D", 183.0),
    ("Ryzen 9 9900X3D", 166.0),
    ("Ryzen 7 9800X3D", 183.0),
    ("Ryzen 9 9950X", 145.0),
    ("Ryzen 9 9900X", 139.0),
    ("Ryzen 7 9700X", 138.0),
    ("Ryzen 5 9600X", 137.0),
    ("Ryzen 5 9600", 134.0),
    ("Ryzen 5 9500F", 131.0),
    ("Ryzen 9 7950X3D", 160.0),
    ("Ryzen 9 7900X3D", 147.0),
    ("Ryzen 7 7800X3D", 161.0),
    ("Ryzen 5 7600X3D", 152.0),
    ("Ryzen 9 7950X", 134.0),
    ("Ryzen 9 7900X", 132.0),
    ("Ryzen 9 7900", 128.0),
    ("Ryzen 7 7700X", 133.0),
    ("Ryzen 7 7700", 129.0),
    ("Ryzen 5 7600X", 127.0),
    ("Ryzen 5 7600", 123.0),
    ("Ryzen 5 7500F", 120.0),
    ("Ryzen 5 7400F", 114.0),
    ("Ryzen 7 8700G", 101.0),
    ("Ryzen 7 8700F", 102.0),
    ("Ryzen 5 8600G", 98.0),
    ("Ryzen 5 8500G", 84.0),
    ("Ryzen 5 8400F", 99.0),
    ("Ryzen 7 5800X3D", 130.0),
    ("Ryzen 7 5700X3D", 121.0),
    ("Ryzen 5 5600X3D", 122.0),
    ("Ryzen 5 5500X3D", 110.0),
    ("Ryzen 9 5950X", 110.0),
    ("Ryzen 9 5900X", 109.0),
    ("Ryzen 9 5900XT", 109.0),
    ("Ryzen 7 5800XT", 107.0),
    ("Ryzen 7 5800X", 106.0),
    ("Ryzen 7 5700X", 103.0),
    ("Ryzen 7 5700G", 88.0),
    ("Ryzen 7 5700", 90.0),
    ("Ryzen 5 5600XT", 103.0),
    ("Ryzen 5 5600X", 102.0),
    ("Ryzen 5 5600T", 101.0),
    ("Ryzen 5 5600", 100.0),
    ("Ryzen 5 5600GT", 86.0),
    ("Ryzen 5 5600G", 84.0),
    ("Ryzen 5 5500GT", 84.0),
    ("Ryzen 5 5500", 82.0),
    ("Ryzen 3 5300G", 72.0),
    ("Ryzen 5 4600G", 70.0),
    ("Ryzen 5 4500", 68.0),
    ("Ryzen 3 4100", 60.0),
    ("Ryzen 9 3950X", 82.0),
    ("Ryzen 9 3900X", 81.0),
    ("Ryzen 7 3800X", 79.0),
    ("Ryzen 7 3700X", 78.0),
    ("Ryzen 5 3600XT", 77.0),
    ("Ryzen 5 3600X", 76.0),
    ("Ryzen 5 3600", 74.0),
    ("Ryzen 5 3500X", 70.0),
    ("Ryzen 5 3500", 67.0),
    ("Ryzen 3 3300X", 73.0),
    ("Ryzen 3 3100", 63.0),
    ("Ryzen 5 3400G", 52.0),
    ("Ryzen 3 3200G", 48.0),
    ("Ryzen 7 2700X", 65.0),
    ("Ryzen 7 2700", 62.0),
    ("Ryzen 5 2600X", 63.0),
    ("Ryzen 5 2600", 60.0),
    ("Ryzen 5 2400G", 48.0),
    ("Ryzen 3 2200G", 44.0),
    ("Ryzen 7 1800X", 57.0),
    ("Ryzen 7 1700X", 56.0),
    ("Ryzen 7 1700", 54.0),
    ("Ryzen 5 1600X", 55.0),
    ("Ryzen 5 1600", 53.0),
    ("Ryzen 5 1500X", 45.0),
    ("Ryzen 5 1400", 43.0),
    ("Ryzen 3 1200", 38.0),
    ("Core Ultra 9 285K", 135.0),
    ("Core Ultra 7 270K Plus", 145.0),
    ("Core Ultra 5 250K Plus", 138.0),
    ("Core Ultra 7 265K", 133.0),
    ("Core Ultra 7 265", 127.0),
    ("Core Ultra 5 245K", 127.0),
    ("Core Ultra 5 225", 118.0),
    ("Core i9-14900K", 147.0),
    ("Core i9-14900", 138.0),
    ("Core i7-14700K", 144.0),
    ("Core i7-14700", 134.0),
    ("Core i5-14600K", 137.0),
    ("Core i5-14500", 112.0),
    ("Core i5-14400", 109.0),
    ("Core i3-14100", 98.0),
    ("Core i9-13900K", 145.0),
    ("Core i9-13900", 134.0),
    ("Core i7-13700K", 143.0),
    ("Core i7-13700", 129.0),
    ("Core i5-13600K", 134.0),
    ("Core i5-13500", 110.0),
    ("Core i5-13400", 107.0),
    ("Core i3-13100", 96.0),
    ("Core i9-12900K", 127.0),
    ("Core i9-12900", 118.0),
    ("Core i7-12700K", 124.0),
    ("Core i7-12700", 115.0),
    ("Core i5-12600K", 115.0),
    ("Core i5-12600", 106.0),
    ("Core i5-12500", 104.0),
    ("Core i5-12400", 102.0),
    ("Core i3-12100", 93.0),
    ("Core i9-11900K", 103.0),
    ("Core i7-11700K", 100.0),
    ("Core i7-11700", 94.0),
    ("Core i5-11600K", 97.0),
    ("Core i5-11500", 90.0),
    ("Core i5-11400", 88.0),
    ("Core i9-10900K", 102.0),
    ("Core i9-10850K", 101.0),
    ("Core i7-10700K", 97.0),
    ("Core i7-10700", 92.0),
    ("Core i5-10600K", 91.0),
    ("Core i5-10500", 83.0),
    ("Core i5-10400", 80.0),
    ("Core i3-10105", 68.0),
    ("Core i3-10100", 67.0),
    ("Core i9-9900K", 94.0),
    ("Core i7-9700K", 88.0),
    ("Core i7-9700", 82.0),
    ("Core i5-9600K", 79.0),
    ("Core i5-9400", 72.0),
    ("Core i3-9100", 57.0),
    ("Core i7-8700K", 88.0),
    ("Core i7-8700", 82.0),
    ("Core i5-8600K", 76.0),
    ("Core i5-8400", 70.0),
    ("Core i3-8100", 53.0),
    ("Core i7-7700K", 70.0),
    ("Core i7-7700", 65.0),
    ("Core i5-7600K", 57.0),
    ("Core i5-7500", 52.0),
    ("Core i5-7400", 49.0),
    ("Core i3-7100", 46.0),
    ("Core i7-6700K", 66.0),
    ("Core i7-6700", 61.0),
    ("Core i5-6600K", 54.0),
    ("Core i5-6500", 49.0),
    ("Core i5-6400", 45.0),
    ("Core i7-4790K", 58.0),
    ("Core i7-4790", 54.0),
    ("Core i7-4770", 52.0),
    ("Core i5-4690K", 47.0),
    ("Core i5-4590", 44.0),
    ("Core i5-4460", 41.0),
    ("Core i7-3770K", 47.0),
    ("Core i7-3770", 45.0),
    ("Core i5-3570", 39.0),
    ("Core i5-3470", 37.0),
    ("Core i7-2600", 39.0),
    ("Core i5-2500", 34.0),
    ("Core i5-2400", 32.0),
    ("Xeon E5-2699 v4", 56.0),
    ("Xeon E5-2690 v4", 57.0),
    ("Xeon E5-2680 v4", 55.0),
    ("Xeon E5-2650 v4", 48.0),
    ("Xeon E5-2690 v3", 54.0),
    ("Xeon E5-2680 v3", 52.0),
    ("Xeon E5-2670 v3", 51.0),
    ("Xeon E5-2666 v3", 54.0),
    ("Xeon E5-2650 v3", 47.0),
    ("Xeon E5-2640 v3", 48.0),
    ("Xeon E5-2620 v3", 44.0),
    // Laptops
    ("Ryzen 9 9955HX3D", 155.0),
    ("Ryzen 9 9955HX", 130.0),
    ("Ryzen AI Max+ 395", 122.0),
    ("Ryzen AI 9 HX 370", 102.0),
    ("Ryzen AI 9 365", 99.0),
    ("Ryzen AI 7 350", 95.0),
    ("Ryzen AI 5 340", 90.0),
    ("Ryzen 7 260", 100.0),
    ("Ryzen 5 240", 97.0),
    ("Ryzen 9 8945HS", 102.0),
    ("Ryzen 7 8845HS", 101.0),
    ("Ryzen 7 8840HS", 99.0),
    ("Ryzen 7 8840U", 90.0),
    ("Ryzen 5 8645HS", 98.0),
    ("Ryzen Z1 Extreme", 92.0),
    ("Ryzen 9 7945HX3D", 142.0),
    ("Ryzen 9 7945HX", 122.0),
    ("Ryzen 9 7940HS", 103.0),
    ("Ryzen 7 7840HS", 101.0),
    ("Ryzen 7 7735HS", 87.0),
    ("Ryzen 7 7735H", 87.0),
    ("Ryzen 7 7730U", 75.0),
    ("Ryzen 5 7640HS", 98.0),
    ("Ryzen 5 7535HS", 84.0),
    ("Ryzen 5 7530U", 72.0),
    ("Ryzen 5 7520U", 45.0),
    ("Ryzen 9 6900HX", 90.0),
    ("Ryzen 9 6900HS", 89.0),
    ("Ryzen 7 6800H", 87.0),
    ("Ryzen 7 6800HS", 86.0),
    ("Ryzen 5 6600H", 84.0),
    ("Ryzen 9 5980HX", 88.0),
    ("Ryzen 9 5900HX", 86.0),
    ("Ryzen 9 5900HS", 85.0),
    ("Ryzen 7 5800H", 84.0),
    ("Ryzen 7 5825U", 75.0),
    ("Ryzen 7 5700U", 64.0),
    ("Ryzen 5 5600H", 82.0),
    ("Ryzen 5 5625U", 72.0),
    ("Ryzen 5 5500U", 62.0),
    ("Ryzen 7 4800H", 68.0),
    ("Ryzen 5 4600H", 66.0),
    ("Ryzen 5 4500U", 58.0),
    ("Ryzen 7 3750H", 46.0),
    ("Ryzen 5 3550H", 42.0),
    ("Ryzen 5 3500U", 40.0),
    ("Core Ultra 9 275HX", 130.0),
    ("Core Ultra 7 255HX", 125.0),
    ("Core Ultra 9 285H", 103.0),
    ("Core Ultra 7 255H", 100.0),
    ("Core Ultra 5 225H", 94.0),
    ("Core Ultra 7 258V", 84.0),
    ("Core Ultra 5 226V", 80.0),
    ("Core Ultra 9 185H", 91.0),
    ("Core Ultra 7 155H", 88.0),
    ("Core Ultra 5 125H", 85.0),
    ("Core i9-14900HX", 126.0),
    ("Core i7-14700HX", 120.0),
    ("Core i7-14650HX", 115.0),
    ("Core i5-14450HX", 106.0),
    ("Core i9-13980HX", 126.0),
    ("Core i9-13900HX", 124.0),
    ("Core i9-13900H", 104.0),
    ("Core i7-13700HX", 113.0),
    ("Core i7-13700H", 103.0),
    ("Core i7-13650HX", 108.0),
    ("Core i7-13620H", 100.0),
    ("Core i5-13500HX", 104.0),
    ("Core i5-13500H", 97.0),
    ("Core i5-13450HX", 101.0),
    ("Core i5-13420H", 90.0),
    ("Core i7-1355U", 68.0),
    ("Core i5-1335U", 65.0),
    ("Core i9-12900H", 103.0),
    ("Core i7-12800HX", 112.0),
    ("Core i7-12700H", 101.0),
    ("Core i7-12650H", 98.0),
    ("Core i5-12500H", 95.0),
    ("Core i5-12450H", 88.0),
    ("Core i7-1255U", 65.0),
    ("Core i5-1235U", 62.0),
    ("Core i9-11980HK", 90.0),
    ("Core i9-11900H", 88.0),
    ("Core i7-11800H", 86.0),
    ("Core i5-11400H", 80.0),
    ("Core i5-11260H", 78.0),
    ("Core i7-11370H", 64.0),
    ("Core i5-11300H", 62.0),
    ("Core i7-1165G7", 58.0),
    ("Core i5-1135G7", 55.0),
    ("Core i9-10980HK", 80.0),
    ("Core i7-10870H", 78.0),
    ("Core i7-10750H", 72.0),
    ("Core i5-10300H", 62.0),
    ("Core i5-10210U", 45.0),
    ("Core i9-9880H", 76.0),
    ("Core i7-9750H", 66.0),
    ("Core i5-9300H", 56.0),
    ("Core i7-8750H", 63.0),
    ("Core i5-8300H", 55.0),
    ("Core i5-8250U", 40.0),
    ("Core i7-7700HQ", 52.0),
    ("Core i5-7300HQ", 42.0),
    ("Core i7-6700HQ", 49.0),
];

/// Reduces the name to the essentials: "NVIDIA GeForce RTX 3060 Laptop GPU" and "GeForce RTX 3060 Laptop" become the
/// same text.
fn key(name: &str) -> String {
    let mut s = name.to_lowercase();
    // "AMD Ryzen 7 8845HS w/ Radeon 780M Graphics", "... @ 2.30GHz", "GPU (16GB)"
    for cut in [" w/", " with radeon", " @"] {
        if let Some(i) = s.find(cut) {
            s.truncate(i);
        }
    }
    for mark in ["(r)", "(tm)", "®", "™"] {
        s = s.replace(mark, " ");
    }
    while let (Some(a), Some(b)) = (s.find('('), s.find(')')) {
        if a > b {
            break;
        }
        s.replace_range(a..=b, " ");
    }
    const NOISE: &[&str] = &[
        "nvidia",
        "geforce",
        "amd",
        "radeon",
        "intel",
        "graphics",
        "gpu",
        "cpu",
        "processor",
        "core",
        "series",
        "pro",
        "design",
        "with",
        "gen",
        "apu",
    ];
    s.split_whitespace()
        .filter(|w| !NOISE.contains(w))
        // "11th", "13th" and "8-core"
        .filter(|w| !(w.ends_with("-core") || (w.len() <= 4 && w.ends_with("th") && w.as_bytes()[0].is_ascii_digit())))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gpu {
    pub name: &'static str,
    pub index: f64,
    /// Zero on integrated graphics.
    pub vram_gb: f64,
    /// The name that Windows shows doesn't tell the exact model: this is the closest one.
    pub loose: bool,
}

impl Gpu {
    pub fn integrated(&self) -> bool {
        self.vram_gb == 0.0
    }

    pub fn portable(&self) -> bool {
        // On Radeon and Arc, the letter M or S next to the number means laptop: "RX 7600M XT", "RX 7600S".
        let mobile = |w: &str| w.ends_with(['M', 'S']) && w.starts_with(|c: char| c.is_ascii_digit() || c == 'A');
        self.name.ends_with("Laptop") || self.name.starts_with("GeForce MX") || self.name.split(' ').any(mobile)
    }

    /// Some cards were sold with more or less memory under the same name, and a few of them with another chip too.
    pub fn with_memory(self, gb: f64) -> Gpu {
        if self.integrated() || gb <= 0.0 {
            return self;
        }
        let version = format!("{} {:.0}GB", self.name, gb);
        let index = GPUS.iter().find(|g| g.0 == version);
        let (name, index) = index.map_or((self.name, self.index), |g| (g.0, g.1 as f64));
        Gpu { name, index, vram_gb: gb, ..self }
    }
}

/// Laptop cards use slower versions, sometimes with the same name as the desktop ones.
pub fn gpu(name: &str, portable: bool, cpu: &str) -> Option<Gpu> {
    let mut k = key(name);
    let max_q = k.contains("max-q");
    if max_q {
        k = k.replace("max-q", "").split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let find =
        |k: &str, loose: bool| {
            GPUS.iter()
                .find(|(n, ..)| if *n == "Arc Graphics" { k == "arc" } else { key(n) == k })
                .map(|(n, i, v)| Gpu { name: n, index: *i as f64, vram_gb: *v as f64, loose })
        };
    let laptop = |loose| find(&format!("{k} laptop"), loose);
    // Since the RTX 30, the driver writes "Laptop GPU" in the name. Without it, on a laptop, the card is in an external
    // box.
    let says = ["rtx 3", "rtx 4", "rtx 5"].iter().any(|g| k.starts_with(g));
    let shared = k.starts_with("rtx 2") || k.starts_with("gtx ");
    let g = match k.as_str() {
        // "AMD Radeon(TM) Graphics" doesn't tell the model; the processor does.
        "" => integrated(cpu).and_then(|k| find(k, false)),
        // Chips of very different strengths carry these names.
        "uhd" | "iris xe" | "iris plus" | "hd" | "arc" => find(&k, true),
        _ if (portable || max_q) && !says => laptop(max_q).or_else(|| find(&k, max_q || shared)),
        _ => find(&k, max_q).or_else(|| laptop(max_q)),
    }?;
    // The Max-Q version trades performance for a lower power draw.
    Some(Gpu { index: g.index * if max_q { 0.87 } else { 1.0 }, ..g })
}

/// Integrated graphics of the Ryzen, which Windows shows only as "AMD Radeon(TM) Graphics".
fn integrated(cpu: &str) -> Option<&'static str> {
    let k = key(cpu);
    let has = |list: &[&str]| list.iter().any(|m| k.ends_with(m));
    Some(match () {
        _ if has(&[
            "8700g",
            "8845hs",
            "8945hs",
            "8840hs",
            "8840u",
            "7840hs",
            "7940hs",
            "z1 extreme",
            "ryzen 7 260",
        ]) =>
        {
            "780m"
        }
        _ if has(&["8600g", "8645hs", "7640hs", "ryzen 5 240"]) => "760m",
        _ if has(&["8500g"]) => "740m",
        _ if has(&["6800h", "6800hs", "6900hx", "6900hs", "7735hs", "7735h"]) => "680m",
        _ if has(&["6600h", "7535hs"]) => "660m",
        _ if has(&["hx 370"]) => "890m",
        _ if has(&["ai 9 365"]) => "880m",
        _ if has(&["5700g", "5800h", "5900hx", "5900hs", "5980hx", "5825u", "7730u", "5700u"]) => "vega 8",
        _ if has(&["5600g", "5600gt", "5500gt", "4600g", "5600h", "5625u", "7530u", "5500u"]) => "vega 7",
        _ if has(&["5300g", "4600h", "4500u"]) => "vega 6",
        _ if has(&["7520u"])
            || k.contains(" 7900")
            || k.contains(" 7600")
            || k.contains(" 7700")
            || k.contains(" 7950") =>
        {
            "610m"
        }
        _ if k.contains(" 7800x")
            || k.contains(" 9600")
            || k.contains(" 9700")
            || k.contains(" 9800")
            || k.contains(" 9900")
            || k.contains(" 9950") =>
        {
            "610m"
        }
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cpu {
    pub name: &'static str,
    pub index: f64,
    /// Only the common version of this model is in the table.
    pub loose: bool,
}

pub fn cpu(name: &str) -> Option<Cpu> {
    let k = key(name);
    let find =
        |k: &str, loose| CPUS.iter().find(|(n, _)| key(n) == k).map(|(name, i)| Cpu { name, index: *i as f64, loose });
    // F = no integrated graphics, S = selected chip with a slightly higher clock: the performance is that of the common
    // version.
    find(&k, false)
        .or_else(|| find(k.strip_suffix("kf").map(|b| format!("{b}k"))?.as_str(), false))
        .or_else(|| find(k.strip_suffix("ks").map(|b| format!("{b}k"))?.as_str(), false))
        .or_else(|| find(k.strip_suffix('f')?, false))
        // Outside Intel and desktop AMD, "K" without an equivalent version in the table.
        .or_else(|| find(k.strip_suffix('k')?, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_names_that_windows_shows() {
        let g = |n: &str, portable| gpu(n, portable, "").map(|g| (g.name, g.index));
        assert_eq!(g("NVIDIA GeForce RTX 3060 Laptop GPU", true), Some(("GeForce RTX 3060 Laptop", 90.0)));
        assert_eq!(g("NVIDIA GeForce RTX 3060", false), Some(("GeForce RTX 3060", 100.0)));
        // Same name on laptop and desktop.
        assert_eq!(g("NVIDIA GeForce GTX 1650", true).unwrap().0, "GeForce GTX 1650 Laptop");
        assert_eq!(g("NVIDIA GeForce GTX 1650", false).unwrap().0, "GeForce GTX 1650");
        let q = g("NVIDIA GeForce RTX 2070 with Max-Q Design", true).unwrap();
        assert!(q.0 == "GeForce RTX 2070 Laptop" && q.1 < 80.0);
        assert_eq!(g("Radeon RX 580 Series", false).unwrap().0, "Radeon RX 580");
        assert_eq!(g("AMD Radeon RX 6600 XT", false).unwrap().0, "Radeon RX 6600 XT");
        assert_eq!(g("Intel(R) Arc(TM) B580 Graphics", false).unwrap().0, "Arc B580");
        assert_eq!(g("Intel(R) Arc(TM) 140V GPU (16GB)", true).unwrap().0, "Arc 140V");
        assert_eq!(g("Intel(R) Arc(TM) Graphics", true).unwrap().0, "Arc Graphics");
        assert_eq!(g("Intel(R) UHD Graphics", true).unwrap().0, "UHD Graphics");
        assert_eq!(g("Intel(R) UHD Graphics 630", false).unwrap().0, "UHD Graphics 630");
        assert_eq!(g("Intel(R) Iris(R) Xe Graphics", true).unwrap().0, "Iris Xe Graphics");
        assert_eq!(g("Microsoft Basic Render Driver", false), None);
        let i = gpu("AMD Radeon(TM) Graphics", true, "AMD Ryzen 7 5700G with Radeon Graphics").unwrap();
        assert_eq!(i.name, "Radeon Vega 8");
        assert_eq!(
            gpu("AMD Radeon(TM) Graphics", false, "AMD Ryzen 5 7600 6-Core Processor").unwrap().name,
            "Radeon 610M"
        );
        assert!(gpu("AMD Radeon RX 7600M XT", true, "").unwrap().portable());
        assert!(!gpu("NVIDIA GeForce RTX 4070 SUPER", false, "").unwrap().portable());
    }

    /// Since the RTX 30, the driver writes "Laptop GPU" in the name of every laptop card. Without it, on a laptop, the
    /// card is a desktop one in an external box.
    #[test]
    fn a_desktop_card_in_an_external_box_is_not_the_laptop_version() {
        let g = |n: &str| gpu(n, true, "").unwrap();
        assert_eq!(g("NVIDIA GeForce RTX 4070").name, "GeForce RTX 4070");
        assert_eq!(g("NVIDIA GeForce RTX 3060").name, "GeForce RTX 3060");
        assert_eq!(g("NVIDIA GeForce RTX 5080").name, "GeForce RTX 5080");
        assert!(!g("NVIDIA GeForce RTX 4070").loose);
        // Up to the RTX 20, the name is the same on both.
        assert_eq!(g("NVIDIA GeForce RTX 2060").name, "GeForce RTX 2060 Laptop");
        assert_eq!(g("NVIDIA GeForce RTX 2080 SUPER").name, "GeForce RTX 2080 SUPER Laptop");
        assert_eq!(g("NVIDIA GeForce GTX 1080").name, "GeForce GTX 1080 Laptop");
    }

    #[test]
    fn a_mini_pc_with_a_laptop_card_is_recognized() {
        let g = |n: &str| gpu(n, false, "").unwrap();
        assert_eq!(g("NVIDIA GeForce RTX 4070 Laptop GPU").name, "GeForce RTX 4070 Laptop");
        // It exists only on laptops, and the name doesn't say so.
        assert_eq!(g("NVIDIA GeForce RTX 2050").name, "GeForce RTX 2050 Laptop");
    }

    #[test]
    fn says_when_the_match_is_only_approximate() {
        let loose = |n: &str, portable| gpu(n, portable, "").unwrap().loose;
        assert!(!loose("NVIDIA GeForce RTX 3060 Laptop GPU", true));
        assert!(!loose("AMD Radeon RX 6600 XT", false));
        assert!(!loose("Intel(R) UHD Graphics 770", false));
        // The same name covers chips of very different strengths.
        assert!(loose("Intel(R) UHD Graphics", true));
        assert!(loose("Intel(R) Iris(R) Xe Graphics", true));
        assert!(loose("Intel(R) Arc(TM) Graphics", true));
        // The manufacturer of the laptop chooses the power of a Max-Q.
        assert!(loose("NVIDIA GeForce RTX 2070 with Max-Q Design", true));
        // On a laptop, a card of the time of the shared names that has only the desktop version here.
        assert!(loose("NVIDIA GeForce GTX 980", true) && !loose("NVIDIA GeForce GTX 980", false));
        // The processor says which one it is.
        assert!(!gpu("AMD Radeon(TM) Graphics", true, "AMD Ryzen 7 8845HS w/ Radeon 780M Graphics").unwrap().loose);
        let cpu = |n: &str| cpu(n).unwrap();
        assert!(!cpu("Intel(R) Core(TM) i7-14700KF").loose && !cpu("Intel(R) Core(TM) i5-12400F").loose);
        // An overclocked version, with only the common one in the table.
        assert!(cpu("Intel(R) Core(TM) i5-12500K").loose);
    }

    #[test]
    fn the_installed_memory_tells_the_version_of_the_card() {
        let g = |n: &str, gb: f64| gpu(n, false, "").unwrap().with_memory(gb);
        let small = g("NVIDIA GeForce RTX 3060", 8.0);
        assert_eq!((small.name, small.index, small.vram_gb), ("GeForce RTX 3060 8GB", 85.0, 8.0));
        assert_eq!(g("NVIDIA GeForce RTX 3060", 12.0).name, "GeForce RTX 3060");
        assert_eq!(g("NVIDIA GeForce RTX 3080", 11.99).name, "GeForce RTX 3080 12GB");
        assert_eq!(g("NVIDIA GeForce RTX 3050", 6.0).name, "GeForce RTX 3050 6GB");
        assert_eq!(g("NVIDIA GeForce GTX 1060", 3.0).name, "GeForce GTX 1060 3GB");
        // The same chip with half of the memory: only the memory changes.
        let ti = g("NVIDIA GeForce RTX 4060 Ti", 16.0);
        assert_eq!((ti.name, ti.vram_gb), ("GeForce RTX 4060 Ti", 16.0));
        // Integrated graphics use the RAM, and an unknown amount changes nothing.
        assert_eq!(g("Intel(R) UHD Graphics 770", 0.1).vram_gb, 0.0);
        assert_eq!(g("NVIDIA GeForce RTX 3060", 0.0).vram_gb, 12.0);
    }

    #[test]
    fn recognizes_processors() {
        let c = |n: &str| cpu(n).map(|c| c.name);
        assert_eq!(c("11th Gen Intel(R) Core(TM) i7-11800H @ 2.30GHz"), Some("Core i7-11800H"));
        assert_eq!(c("Intel(R) Core(TM) i5-12400F"), Some("Core i5-12400"));
        assert_eq!(c("Intel(R) Core(TM) i7-14700KF"), Some("Core i7-14700K"));
        assert_eq!(c("Intel(R) Core(TM) i9-14900KS"), Some("Core i9-14900K"));
        assert_eq!(c("AMD Ryzen 5 5600X 6-Core Processor             "), Some("Ryzen 5 5600X"));
        assert_eq!(c("AMD Ryzen 7 8845HS w/ Radeon 780M Graphics"), Some("Ryzen 7 8845HS"));
        assert_eq!(c("AMD Ryzen AI 9 HX 370 w/ Radeon 890M"), Some("Ryzen AI 9 HX 370"));
        assert_eq!(c("Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz"), Some("Xeon E5-2680 v4"));
        assert_eq!(c("Intel(R) Core(TM) Ultra 7 155H"), Some("Core Ultra 7 155H"));
        assert_eq!(c("AMD Ryzen 5 7500F 6-Core Processor"), Some("Ryzen 5 7500F"));
        assert_eq!(c("Unknown Processor 9000"), None);
    }

    /// Average FPS of 46 cards at 1080p, 1440p and 4K, all on Ultra, in the GPU ranking of Tom's Hardware (October
    /// 2026), together with the RTX 3060 of 12 GB, which got 61.5, 41.9 and 22.2.
    const RANKING: &[(&str, [f64; 3])] = &[
        ("GeForce RTX 5090", [203.8, 167.3, 110.8]),
        ("GeForce RTX 4090", [183.6, 143.4, 89.1]),
        ("GeForce RTX 5080", [166.9, 128.3, 77.4]),
        ("Radeon RX 7900 XTX", [161.5, 122.3, 70.6]),
        ("GeForce RTX 4080 SUPER", [158.9, 118.6, 69.4]),
        ("GeForce RTX 4080", [157.3, 117.5, 67.5]),
        ("GeForce RTX 5070 Ti", [155.4, 116.8, 68.6]),
        ("Radeon RX 9070 XT", [156.6, 116.5, 65.8]),
        ("Radeon RX 7900 XT", [145.4, 108.0, 59.8]),
        ("GeForce RTX 4070 Ti SUPER", [141.2, 104.0, 58.5]),
        ("Radeon RX 9070", [140.9, 104.0, 57.7]),
        ("GeForce RTX 3090 Ti", [131.7, 99.9, 59.3]),
        ("GeForce RTX 4070 Ti", [135.1, 97.9, 53.9]),
        ("GeForce RTX 5070", [132.6, 96.4, 54.3]),
        ("GeForce RTX 3090", [122.9, 91.5, 53.1]),
        ("GeForce RTX 4070 SUPER", [126.7, 91.2, 49.2]),
        ("Radeon RX 6950 XT", [123.3, 89.5, 48.3]),
        ("GeForce RTX 3080 Ti", [119.6, 89.1, 51.0]),
        ("Radeon RX 9070 GRE", [120.6, 86.6, 46.3]),
        ("Radeon RX 7800 XT", [118.4, 84.7, 45.1]),
        ("Radeon RX 6900 XT", [117.1, 83.9, 44.9]),
        ("GeForce RTX 3080", [111.6, 82.0, 43.9]),
        ("Radeon RX 6800 XT", [111.8, 79.6, 42.2]),
        ("GeForce RTX 4070", [111.5, 77.8, 41.3]),
        ("GeForce RTX 5060 Ti", [105.2, 73.4, 40.2]),
        ("Radeon RX 7700 XT", [102.9, 72.7, 38.0]),
        ("Radeon RX 9060 XT", [98.3, 67.3, 35.2]),
        ("GeForce RTX 3070 Ti", [94.6, 66.9, 26.0]),
        ("Radeon RX 7600 XT", [102.1, 50.2, 25.5]),
        ("GeForce RTX 3070", [87.2, 58.2, 26.2]),
        ("GeForce RTX 4060 Ti", [88.0, 58.9, 23.9]),
        ("Radeon RX 6750 XT", [83.2, 57.6, 29.6]),
        ("GeForce RTX 5060", [88.5, 59.8, 21.8]),
        ("Radeon RX 6700 XT", [79.2, 54.3, 28.0]),
        ("Arc B580", [71.5, 50.7, 27.6]),
        ("GeForce RTX 3060 Ti", [74.2, 51.0, 19.4]),
        ("GeForce RTX 4060", [71.5, 47.6, 17.4]),
        ("Radeon RX 7600", [69.9, 45.4, 18.4]),
        ("GeForce RTX 5050", [69.3, 45.2, 17.0]),
        ("Arc B570", [63.5, 44.3, 19.6]),
        ("Radeon RX 6650 XT", [64.3, 38.0, 19.0]),
        ("Radeon RX 6600 XT", [62.7, 40.7, 17.3]),
        ("Radeon RX 6600", [51.9, 24.8, 14.5]),
        ("GeForce RTX 3050", [44.6, 29.8, 12.6]),
    ];

    /// Gaming performance at 1080p of 30 processors in the CPU ranking of Tom's Hardware (October 2026), where 100 is
    /// the fastest one.
    const CPU_RANKING: &[(&str, f64)] = &[
        ("Ryzen 7 9850X3D", 100.0),
        ("Ryzen 7 9800X3D", 97.0),
        ("Ryzen 9 9950X3D", 95.7),
        ("Ryzen 9 9900X3D", 86.9),
        ("Ryzen 7 7800X3D", 85.6),
        ("Ryzen 9 7950X3D", 83.9),
        ("Ryzen 5 7600X3D", 80.6),
        ("Core i9-14900K", 78.2),
        ("Core Ultra 7 270K Plus", 77.5),
        ("Ryzen 9 7900X3D", 77.1),
        ("Ryzen 9 9950X", 76.9),
        ("Core i9-13900K", 76.8),
        ("Core i7-14700K", 76.4),
        ("Core i7-13700K", 75.8),
        ("Ryzen 9 9900X", 73.9),
        ("Core Ultra 5 250K Plus", 73.3),
        ("Core i5-14600K", 72.8),
        ("Ryzen 5 9600X", 72.6),
        ("Core Ultra 9 285K", 71.8),
        ("Ryzen 9 7950X", 71.0),
        ("Core i5-13600K", 70.9),
        ("Ryzen 7 7700X", 70.6),
        ("Core Ultra 7 265K", 70.3),
        ("Ryzen 9 7900X", 69.2),
        ("Ryzen 5 7600X", 67.3),
        ("Core Ultra 5 245K", 67.1),
        ("Core i7-12700K", 65.8),
        ("Core Ultra 5 225", 62.5),
        ("Core i5-12600K", 60.8),
        ("Core i5-14400", 58.0),
    ];

    #[test]
    fn the_indexes_follow_a_published_ranking() {
        const BASE: [f64; 3] = [61.5, 41.9, 22.2];
        for (name, fps) in RANKING {
            let &(_, index, vram) = GPUS.iter().find(|g| g.0 == *name).unwrap();
            // At 1080p the processor holds the strongest cards back, and with 8 GB the average of 1440p and 4K tells
            // about the lack of memory, which the estimate counts apart.
            let compare: &[usize] = if vram >= 12.0 { &[1, 2] } else { &[0] };
            for &r in compare {
                let real = 100.0 * fps[r] / BASE[r];
                let off = index as f64 / real - 1.0;
                assert!(off.abs() <= 0.14, "{name}: {index} here, {real:.0} in the ranking ({:+.0}%)", off * 100.0);
            }
        }
        let find = |name: &str| CPUS.iter().find(|c| c.0 == name).unwrap().1 as f64;
        let base = find("Ryzen 5 7600X") / 67.3;
        for (name, score) in CPU_RANKING {
            let (here, real) = (find(name), score * base);
            assert!((here / real - 1.0).abs() <= 0.03, "{name}: {here} here, {real:.0} in the ranking");
        }
    }

    /// The distance between two cards, in averages of many games.
    #[test]
    fn versions_of_a_card_keep_the_published_distance() {
        let cases = [
            // Notebookcheck, average of all the games in common. With 30 to 70 FPS it is 0.91.
            ("GeForce RTX 3060 Laptop", "GeForce RTX 3060", 0.86, 0.91),
            ("GeForce RTX 3050 Laptop", "GeForce RTX 3060 Laptop", 0.59, 0.62),
            ("GeForce GTX 1650 Laptop", "GeForce RTX 2050 Laptop", 0.93, 0.93),
            // Notebookcheck about the RTX 40: "very similar" and "comparable".
            ("GeForce RTX 4070 Laptop", "GeForce RTX 3080 Ti Laptop", 0.97, 1.0),
            ("GeForce RTX 4060 Laptop", "GeForce RTX 3070 Ti Laptop", 0.96, 1.0),
            // TechSpot, with 115 W on the laptop.
            ("GeForce RTX 3070", "GeForce RTX 3070 Laptop", 1.30, 1.35),
            ("GeForce RTX 3060 Laptop", "GeForce RTX 2060 Laptop", 1.19, 1.22),
            ("GeForce RTX 3060 Laptop", "GeForce GTX 1060 Laptop", 1.70, 1.72),
            // TechSpot, versions with another amount of memory, which are also other chips.
            ("GeForce RTX 3060 8GB", "GeForce RTX 3060", 0.85, 0.85),
            ("GeForce RTX 3050 6GB", "GeForce RTX 3050", 0.82, 0.82),
            ("GeForce RTX 3080 12GB", "GeForce RTX 3080", 1.05, 1.06),
            ("GeForce RTX 2060 12GB", "GeForce RTX 2060", 1.04, 1.05),
        ];
        let find = |name: &str| GPUS.iter().find(|g| g.0 == name).unwrap_or_else(|| panic!("no {name}")).1 as f64;
        for (a, b, low, high) in cases {
            let here = find(a) / find(b);
            assert!(
                here > low - 0.04 && here < high + 0.04,
                "{a} is {here:.2} of {b}, and it should be {low} to {high}"
            );
        }
    }

    #[test]
    fn tables_without_repetition() {
        for (i, a) in GPUS.iter().enumerate() {
            assert!(a.1 > 0.0 && a.2 >= 0.0);
            assert!(GPUS[i + 1..].iter().all(|b| b.0 != a.0), "{}", a.0);
        }
        for (i, a) in CPUS.iter().enumerate() {
            assert!(CPUS[i + 1..].iter().all(|b| key(b.0) != key(a.0)), "{}", a.0);
        }
    }
}
