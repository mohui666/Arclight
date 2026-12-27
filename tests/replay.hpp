// SPDX-License-Identifier: LGPL-2.1-or-later
// Only standard Win32 synchronization, clocks and file APIs. No backend checks.
// A 120-frame warmup runs before collecting frame intervals.
#pragma once
#include <atomic>
#include <cstdint>
#include <cstring>

struct Actor {
    int32_t x, y, vx, vy;
    uint32_t phase, tint, projected, gain;
};
static_assert(sizeof(Actor) == 32);
extern "C" uint32_t arc_simulate(Actor *, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);

namespace replay {
constexpr int Workers = 3, Group = 1024, Passes = 4, Warmup = 120;

// The diagnostic executable runs in a disposable directory. Never write
// frames in the shipped build. A texture can have padding between rows.
#ifdef ARC_TEST_CAPTURE
template<class Vertex>
bool capture(const void *data, unsigned pitch, unsigned width, unsigned height,
             const std::vector<Vertex> &vertices) {
    static_assert(sizeof(Vertex) == 5 * sizeof(float));
    wchar_t name[32768]{};
    const DWORD n = GetModuleFileNameW(nullptr, name, 32760);
    if (!n || n >= 32760 || pitch < width * sizeof(uint32_t)) return false;
    wcscat(name, L".frame");
    FILE *out = _wfopen(name, L"wb");
    if (!out) return false;
    bool ok = true;
    auto row = static_cast<const unsigned char *>(data);
    for (unsigned y = 0; y < height && ok; ++y)
        ok = fwrite(row + size_t(pitch) * y, sizeof(uint32_t), width, out) == width;
    if (ok)
        ok = fwrite(vertices.data(), sizeof(Vertex), vertices.size(), out) == vertices.size();
    return fclose(out) == 0 && ok;
}
#else
template<class Vertex>
constexpr bool capture(const void *, unsigned, unsigned, unsigned, const std::vector<Vertex> &) {
    return true;
}
#endif
static uint32_t fold(uint32_t acc, uint32_t v) {
    return ((acc << 7) | (acc >> 25)) ^ (v * 2654435761U);
}
[[noreturn]] static void failed(const char *why) {
    fprintf(stderr, "ArcReplay: %s, Windows error %lu\n", why, GetLastError());
    fflush(stderr);
    ExitProcess(6);
}
static void check(bool valid, const char *message) {
    if (!valid) failed(message);
}
static int64_t ticks() {
    LARGE_INTEGER time;
    check(QueryPerformanceCounter(&time), "clock");
    return time.QuadPart;
}
static uint64_t kernel_and_user() {
    FILETIME start, end, k, u;
    if (!GetProcessTimes(GetCurrentProcess(), &start, &end, &k, &u)) return 0;
    return ((uint64_t(k.dwHighDateTime) << 32) | k.dwLowDateTime)
        + ((uint64_t(u.dwHighDateTime) << 32) | u.dwLowDateTime);
}
struct alignas(64) Job {
    HANDLE task, done, stop, thread;
    Actor *actors;
    uint32_t base, frame, pass, terrain, sum;
    std::atomic<unsigned> issued{0}, completed{0};
    static DWORD WINAPI run(void *arg) {
        Job &job = *static_cast<Job *>(arg);
        HANDLE waits[] = {job.stop, job.task};
        unsigned count = 0;
        for (;;) {
            DWORD rc = WaitForMultipleObjects(2, waits, FALSE, INFINITE);
            if (rc == WAIT_OBJECT_0) return 0;
            check(rc == WAIT_OBJECT_0+1 && job.issued.load(std::memory_order_acquire) == ++count, "worker request");
            job.sum = arc_simulate(job.actors, Group, job.base, job.frame, job.pass, job.terrain);
            job.completed.store(count, std::memory_order_release);
            check(SetEvent(job.done), "worker done");
        }
    }
};

class Scene {
    std::array<Job, Workers> jobs{};
    HANDLE ready[Workers]{}, stop = nullptr, stream = INVALID_HANDLE_VALUE;
    std::vector<uint32_t> chunk = std::vector<uint32_t>(16384);
    unsigned serial = 0;
    uint32_t terrain = 0;
public:
    uint32_t digest = 0, vertices_hash = 0, pixels_hash = 0;
    std::vector<Actor> actors = std::vector<Actor>(Group * (Workers + 1));
    void start() {
        stop = CreateEventW(nullptr,TRUE,FALSE,nullptr);
        check(stop != nullptr, "stop event");
        wchar_t tmp[MAX_PATH+1]{}, file[MAX_PATH+1]{};
        DWORD len = GetTempPathW(MAX_PATH,tmp);
        check(len > 0 && len < MAX_PATH && GetTempFileNameW(tmp,L"arc",0,file), "temporary path");
        stream = CreateFileW(file, GENERIC_READ|GENERIC_WRITE,0,nullptr,OPEN_EXISTING,
                             FILE_ATTRIBUTE_TEMPORARY|FILE_FLAG_DELETE_ON_CLOSE,nullptr);
        check(stream != INVALID_HANDLE_VALUE, "temporary pack");
        uint32_t seed = 37;
        for (int page=0; page<32; page++) {
            for (auto &v:chunk) { seed = seed*1664525u + 1013904223u; v=seed; }
            DWORD n=0;
            check(WriteFile(stream,chunk.data(),65536,&n,nullptr) && n==65536, "populate pack");
        }
        for (int i=0; i<Workers; i++) {
            auto &j=jobs[i];
            j.task = CreateEventW(nullptr,FALSE,FALSE,nullptr);
            j.done = ready[i] = CreateEventW(nullptr,FALSE,FALSE,nullptr);
            j.stop = stop;
            j.base = i * Group;
            j.actors = actors.data()+j.base;
            check(j.task && j.done,"worker events");
            j.thread = CreateThread(nullptr,0,Job::run,&j,0,nullptr);
            check(j.thread != nullptr,"worker");
        }
    }
    void step(uint32_t frame) {
        if (!(frame & 7)) {
            DWORD bytes = 0;
            DWORD at = ((frame/8*17) % 32)*65536;
            check(SetFilePointer(stream,at,nullptr,FILE_BEGIN)==at &&
                  ReadFile(stream,chunk.data(),65536,&bytes,nullptr) && bytes==65536, "stream pack");
            for (auto sample:chunk) terrain = fold(terrain,sample);
        }
        for (int pass=0; pass<Passes; pass++) {
            ++serial;
            for (auto &j:jobs) {
                j.frame=frame; j.terrain=terrain; j.pass=pass;
                j.issued.store(serial, std::memory_order_release);
                check(SetEvent(j.task),"dispatch");
            }
            uint32_t sum=arc_simulate(actors.data()+Workers*Group,Group,Workers*Group,frame,pass,terrain);
            check(WaitForMultipleObjects(Workers,ready,TRUE,10000)==WAIT_OBJECT_0, "frame barrier");
            for (auto &j:jobs) {
                check(j.completed.load(std::memory_order_acquire)==serial,"frame completion");
                sum += j.sum;
            }
            digest=fold(digest,sum);
        }
    }
    void finish() {
        check(SetEvent(stop), "shutdown");
        for (auto &j:jobs) {
            check(WaitForSingleObject(j.thread,5000)==WAIT_OBJECT_0,"join");
            CloseHandle(j.thread);
            CloseHandle(j.task);
            CloseHandle(j.done);
        }
        CloseHandle(stop);
        CloseHandle(stream);
    }
};

struct Meter {
    const char *mode;
    int64_t last=0, begin=0, frequency=0;
    uint64_t cpu=0;
    std::vector<int64_t> times;
    explicit Meter(const char *label, int frames) : mode(label) {
        LARGE_INTEGER freq;
        check(QueryPerformanceFrequency(&freq) && freq.QuadPart>0,"QPC frequency");
        frequency=freq.QuadPart;
        times.reserve(frames);
    }
    void mark(int frame) {
        if (frame == Warmup - 1) {
            cpu=kernel_and_user();
            last=begin=ticks();
        } else if (frame>=Warmup) {
            int64_t t=ticks();
            times.push_back(t-last);
            last=t;
        }
    }
    void report(const Scene &scene, int w, int h, bool raw) {
        uint64_t end=kernel_and_user();
        check(!times.empty() && last>begin, "no measured frames");
        if (raw) {
            printf("Intervals %lld", (long long)frequency);
            for (auto d:times) printf(" %lld", (long long)d);
            printf("\n");
        }
        std::sort(times.begin(),times.end());
        const auto ms=[&](size_t p){return times[(times.size()*p+999)/1000-1]*1000.0/frequency;};
        const auto misses=[&](int rate){
            return int(std::count_if(times.begin(),times.end(),[&](int64_t t){return t*rate>frequency;}));
        };
        size_t n=(times.size()+99)/100;
        double tail=0;
        for (size_t i=0;i<n;i++) tail+=times[times.size()-1-i];
        double seconds=double(last-begin)/frequency;
        printf("ArcReplay: {\"mode\":\"%s\",\"arch\":%d,\"actors\":%d,\"jobs\":%d,\"frames\":%u,"
               "\"width\":%d,\"height\":%d,\"seconds\":%.6f,\"cpuMs\":%.3f,\"fps\":%.3f,"
               "\"p50\":%.4f,\"p95\":%.4f,\"p99\":%.4f,\"p999\":%.4f,\"low1\":%.3f,"
               "\"over8\":%d,\"over16\":%d,\"state\":\"%08x\",\"geometry\":\"%08x\",\"pixels\":\"%08x\"}\n",
               mode,int(sizeof(void*)*8),int(scene.actors.size()),Passes*Workers,unsigned(times.size()),w,h,
               seconds,end>cpu?(end-cpu)/10000.0:0.0,times.size()/seconds,ms(500),ms(950),ms(990),ms(999),
               n*double(frequency)/tail,misses(120),misses(60),scene.digest,scene.vertices_hash,scene.pixels_hash);
        fflush(stdout);
    }
};
static int cpu(int count, bool raw) {
    Scene s; Meter meter("cpu",count);
    s.start();
    for (int i=0; i < Warmup+count; ++i) {
        s.step(i);
        meter.mark(i);
    }
    meter.report(s,0,0,raw);
    s.finish();
    return 0;
}
}
