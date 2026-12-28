/* Added by the Hamsooni Zip project, 2026-11: route RtlGenRandom to hz_RtlGenRandom so a fake cryptbase.dll next to the exe is not loaded. */
/* Hamsooni Zip: force-included into every 7-Zip C/C++ file on Windows (build.rs).
   7-Zip's RandGen.cpp calls advapi32!SystemFunction036 (RtlGenRandom) through a static import.
   That export is a forwarder to cryptbase.dll, and the loader resolves it while the exe is
   being loaded — before main() can restrict the DLL search path — so a fake cryptbase.dll
   next to the portable exe was loaded (found on the test_laptop, 3y). We route the call to
   hz_RtlGenRandom (Rust, BCryptGenRandom with the system RNG) instead. */
#ifndef HZ_RNG_H
#define HZ_RNG_H
#ifdef _WIN32
#ifdef __cplusplus
extern "C" {
#endif
unsigned char hz_RtlGenRandom(void *buf, unsigned long len);
#ifdef __cplusplus
}
#endif
#define RtlGenRandom hz_RtlGenRandom
#endif
#endif
