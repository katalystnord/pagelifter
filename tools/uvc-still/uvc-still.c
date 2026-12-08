/*
 * uvc-still — trigger a UVC still image (method 2) on the Joyusing ScanMax 320
 * from user space (RESEARCH.md, "Full-size stills on Linux"). Linux uvcvideo has no still-image support,
 * so we detach it, drive the camera through libusb, and give it back on exit.
 *
 *   uvc-still [-o still.jpg] [-p preview.jpg] [-w seconds] [-f focus]
 *             [-F preview_frame_index] [-S still_frame_index] [-n stills] [-c comp]
 *
 *   -w  seconds of preview before the trigger (AF settle; default 7)
 *   -f  manual focus (AF off, set on the running stream); default: keep AF on
 *   -F  MJPEG frame index for the preview stream (default 11 = 1600x1200)
 *   -S  still frame index (default 1 = 6528x4896)
 *   -n  number of stills to take, 1.5 s apart (default 1)
 *   -c  still compression index (default 0; the descriptor lists 1)
 *
 * Build: cc -O2 -Wall -o uvc-still uvc-still.c $(pkg-config --cflags --libs libusb-1.0)
 * Needs write access to the USB device node (packaging/udev rule).
 */
#include <libusb-1.0/libusb.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define VID 0x3590
#define PID 0x0410
#define IF_VC 0
#define IF_VS 1
#define EP_VIDEO 0x82
#define ALT_VIDEO 11           /* 3 x 1024 bytes per microframe, as Windows used */
#define CT_ID 1                /* camera terminal entity id */

#define SET_CUR 0x01
#define GET_CUR 0x81
#define VS_PROBE 1
#define VS_COMMIT 2
#define VS_STILL_PROBE 3
#define VS_STILL_COMMIT 4
#define VS_STILL_TRIGGER 5
#define CT_FOCUS_ABS 6
#define CT_FOCUS_AUTO 8

#define NXFER 8
#define NPKT 32
#define BUFMAX (34u << 20)     /* still max frame size is 31.85 MB */

static libusb_device_handle *h;
static volatile sig_atomic_t stop;
static int pktsize;

/* frame assembly */
static uint8_t *cur, *last_preview, *last_still;
static size_t cur_len, preview_len, still_len;
static int cur_fid = -1, cur_sti, cur_err;
static int stills_done, previews_done;

static double now(void)
{
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec + ts.tv_nsec / 1e9;
}
static double t0;
#define LOG(...) do { fprintf(stderr, "[%7.3f] ", now() - t0); fprintf(stderr, __VA_ARGS__); } while (0)

static int ctrl(uint8_t req, int iface, int entity, int sel, uint8_t *data, uint16_t len)
{
    uint8_t rt = (req & 0x80) ? 0xA1 : 0x21;
    int r = libusb_control_transfer(h, rt, req, sel << 8, (entity << 8) | iface, data, len, 2000);
    if (r < 0)
        LOG("control req=%#x if=%d ent=%d sel=%d failed: %s\n", req, iface, entity, sel,
            libusb_error_name(r));
    return r;
}

static void finish_frame(void)
{
    if (cur_len > 0) {
        int jpeg = cur_len > 4 && cur[0] == 0xFF && cur[1] == 0xD8;
        if (cur_sti) {
            memcpy(last_still, cur, cur_len);
            still_len = cur_len;
            stills_done++;
            LOG("STILL frame: %zu bytes%s%s\n", cur_len, jpeg ? "" : " (no JPEG SOI!)",
                cur_err ? " (ERR bit seen)" : "");
        } else if (!cur_err && jpeg) {
            memcpy(last_preview, cur, cur_len);
            preview_len = cur_len;
            previews_done++;
        }
    }
    cur_len = 0;
    cur_sti = 0;
    cur_err = 0;
}

static void LIBUSB_CALL on_iso(struct libusb_transfer *x)
{
    if (x->status == LIBUSB_TRANSFER_CANCELLED)
        return;
    for (int i = 0; i < x->num_iso_packets; i++) {
        struct libusb_iso_packet_descriptor *d = &x->iso_packet_desc[i];
        if (d->status != LIBUSB_TRANSFER_COMPLETED || d->actual_length < 2)
            continue;
        uint8_t *p = libusb_get_iso_packet_buffer_simple(x, i);
        uint8_t hl = p[0], info = p[1];
        if (hl < 2 || hl > d->actual_length)
            continue;
        int fid = info & 0x01, eof = info & 0x02, sti = info & 0x20, err = info & 0x40;
        if (cur_fid >= 0 && fid != cur_fid)
            finish_frame();
        cur_fid = fid;
        if (sti)
            cur_sti = 1;
        if (err)
            cur_err = 1;
        size_t n = d->actual_length - hl;
        if (cur_len + n <= BUFMAX) {
            memcpy(cur + cur_len, p + hl, n);
            cur_len += n;
        }
        if (eof) {
            finish_frame();
            cur_fid = -1;
        }
    }
    if (!stop)
        libusb_submit_transfer(x);
}

static void pump(double seconds)
{
    double end = now() + seconds;
    while (!stop && now() < end) {
        struct timeval tv = {0, 50000};
        libusb_handle_events_timeout(NULL, &tv);
    }
}

static int save(const char *path, uint8_t *b, size_t n)
{
    FILE *f = fopen(path, "wb");
    if (!f) { perror(path); return -1; }
    fwrite(b, 1, n, f);
    fclose(f);
    LOG("wrote %s (%zu bytes)\n", path, n);
    return 0;
}

/* bytes per (micro)frame for EP_VIDEO in the given alt setting of IF_VS:
   wMaxPacketSize bits 0-10 = size, bits 11-12 = extra transactions */
static int alt_packet_size(int alt)
{
    struct libusb_config_descriptor *cfg;
    int size = -1;
    if (libusb_get_active_config_descriptor(libusb_get_device(h), &cfg) < 0)
        return -1;
    const struct libusb_interface *itf = &cfg->interface[IF_VS];
    for (int a = 0; a < itf->num_altsetting; a++) {
        const struct libusb_interface_descriptor *d = &itf->altsetting[a];
        if (d->bAlternateSetting != alt)
            continue;
        for (int e = 0; e < d->bNumEndpoints; e++)
            if (d->endpoint[e].bEndpointAddress == EP_VIDEO) {
                int w = d->endpoint[e].wMaxPacketSize;
                size = (w & 0x7FF) * (1 + ((w >> 11) & 3));
            }
    }
    libusb_free_config_descriptor(cfg);
    return size;
}

static void on_sig(int s) { (void)s; stop = 1; }

int main(int argc, char **argv)
{
    const char *out = "still.jpg", *prev = "preview.jpg";
    double wait_s = 7;
    int focus = -1, pframe = 11, sframe = 1, nstills = 1, comp = 0, c, rc = 1;
    while ((c = getopt(argc, argv, "o:p:w:f:F:S:n:c:")) != -1) {
        switch (c) {
        case 'o': out = optarg; break;
        case 'p': prev = optarg; break;
        case 'w': wait_s = atof(optarg); break;
        case 'f': focus = atoi(optarg); break;
        case 'F': pframe = atoi(optarg); break;
        case 'S': sframe = atoi(optarg); break;
        case 'n': nstills = atoi(optarg); break;
        case 'c': comp = atoi(optarg); break;
        default: fprintf(stderr, "see source header for usage\n"); return 2;
        }
    }
    t0 = now();
    signal(SIGINT, on_sig);
    signal(SIGTERM, on_sig);
    cur = malloc(BUFMAX);
    last_preview = malloc(BUFMAX);
    last_still = malloc(BUFMAX);

    if (libusb_init(NULL) < 0) return 1;
    h = libusb_open_device_with_vid_pid(NULL, VID, PID);
    if (!h) {
        fprintf(stderr, "cannot open %04x:%04x (not connected, or no permission — "
                        "install packaging/udev/70-pagelifter-scanmax.rules)\n", VID, PID);
        return 1;
    }
    libusb_set_auto_detach_kernel_driver(h, 1);   /* uvcvideo comes back on release */
    int r;
    if ((r = libusb_claim_interface(h, IF_VC)) < 0 || (r = libusb_claim_interface(h, IF_VS)) < 0) {
        fprintf(stderr, "claim failed: %s (is another program using the camera?)\n",
                libusb_error_name(r));
        goto out;
    }
    LOG("claimed VC+VS interfaces (uvcvideo detached)\n");

    /* --- video probe/commit (UVC 1.0: 26 bytes) --- */
    uint8_t probe[26] = {0};
    probe[0] = 1;                       /* bmHint: dwFrameInterval */
    probe[2] = 1;                       /* bFormatIndex: MJPEG */
    probe[3] = (uint8_t)pframe;         /* bFrameIndex */
    uint32_t ivl = 500000;              /* 50 ms; camera clamps to what the frame supports */
    memcpy(probe + 4, &ivl, 4);
    if (ctrl(SET_CUR, IF_VS, 0, VS_PROBE, probe, 26) < 0) goto out;
    if (ctrl(GET_CUR, IF_VS, 0, VS_PROBE, probe, 26) < 0) goto out;
    uint32_t maxframe, maxpay;
    memcpy(&ivl, probe + 4, 4);
    memcpy(&maxframe, probe + 18, 4);
    memcpy(&maxpay, probe + 22, 4);
    LOG("probe: frame %d interval %.1f ms maxFrame %u maxPayload %u\n", probe[3], ivl / 1e4,
        maxframe, maxpay);
    if (ctrl(SET_CUR, IF_VS, 0, VS_COMMIT, probe, 26) < 0) goto out;

    /* --- still probe/commit (11 bytes) --- */
    uint8_t still[11] = {1, (uint8_t)sframe, (uint8_t)comp};
    if (ctrl(SET_CUR, IF_VS, 0, VS_STILL_PROBE, still, 11) < 0) goto out;
    if (ctrl(GET_CUR, IF_VS, 0, VS_STILL_PROBE, still, 11) < 0) goto out;
    uint32_t smax;
    memcpy(&smax, still + 3, 4);
    LOG("still probe: frame %d compression %d maxFrame %u\n", still[1], still[2], smax);
    if (ctrl(SET_CUR, IF_VS, 0, VS_STILL_COMMIT, still, 11) < 0) goto out;

    /* --- start isochronous streaming --- */
    if ((r = libusb_set_interface_alt_setting(h, IF_VS, ALT_VIDEO)) < 0) {
        LOG("set alt %d failed: %s\n", ALT_VIDEO, libusb_error_name(r));
        goto out;
    }
    pktsize = alt_packet_size(ALT_VIDEO);
    LOG("streaming: alt %d, iso packet %d bytes\n", ALT_VIDEO, pktsize);
    struct libusb_transfer *xs[NXFER];
    for (int i = 0; i < NXFER; i++) {
        xs[i] = libusb_alloc_transfer(NPKT);
        uint8_t *buf = malloc((size_t)pktsize * NPKT);
        libusb_fill_iso_transfer(xs[i], h, EP_VIDEO, buf, pktsize * NPKT, NPKT, on_iso, NULL, 1000);
        libusb_set_iso_packet_lengths(xs[i], pktsize);
        if ((r = libusb_submit_transfer(xs[i])) < 0)
            LOG("submit failed: %s\n", libusb_error_name(r));
    }

    if (focus >= 0) {
        pump(0.8);                      /* lens obeys focus only while streaming */
        uint8_t af = 0;
        ctrl(SET_CUR, IF_VC, CT_ID, CT_FOCUS_AUTO, &af, 1);
        uint16_t f1 = (uint16_t)(focus + 1), f = (uint16_t)focus;
        ctrl(SET_CUR, IF_VC, CT_ID, CT_FOCUS_ABS, (uint8_t *)&f1, 2);
        ctrl(SET_CUR, IF_VC, CT_ID, CT_FOCUS_ABS, (uint8_t *)&f, 2);
        LOG("manual focus %d\n", focus);
    } else {
        uint8_t af = 1;
        ctrl(SET_CUR, IF_VC, CT_ID, CT_FOCUS_AUTO, &af, 1);
        LOG("continuous AF on\n");
    }
    pump(wait_s);
    uint16_t fcur = 0;
    if (ctrl(GET_CUR, IF_VC, CT_ID, CT_FOCUS_ABS, (uint8_t *)&fcur, 2) == 2)
        LOG("GET_CUR focus_absolute = %u (before trigger)\n", fcur);
    LOG("preview frames so far: %d (last %zu bytes)\n", previews_done, preview_len);

    for (int k = 0; k < nstills && !stop; k++) {
        int want = stills_done + 1;
        uint8_t one = 1;
        double tt = now();
        ctrl(SET_CUR, IF_VS, 0, VS_STILL_PROBE, still, 11);
        ctrl(SET_CUR, IF_VS, 0, VS_STILL_COMMIT, still, 11);
        ctrl(SET_CUR, IF_VS, 0, VS_STILL_TRIGGER, &one, 1);
        LOG("still trigger %d sent\n", k + 1);
        while (!stop && stills_done < want && now() - tt < 6)
            pump(0.05);
        if (stills_done < want) {
            LOG("no still frame within 6 s\n");
            break;
        }
        LOG("still %d arrived %.3f s after trigger\n", k + 1, now() - tt);
        char path[512];
        if (nstills == 1)
            snprintf(path, sizeof path, "%s", out);
        else
            snprintf(path, sizeof path, "%.*s-%d.jpg", (int)(strlen(out) > 4 ? strlen(out) - 4 : strlen(out)), out, k + 1);
        save(path, last_still, still_len);
        pump(1.5);
    }
    if (preview_len)
        save(prev, last_preview, preview_len);
    rc = stills_done > 0 ? 0 : 1;

    stop = 1;
    for (int i = 0; i < NXFER; i++)
        libusb_cancel_transfer(xs[i]);
    {
        struct timeval tv = {0, 200000};
        libusb_handle_events_timeout(NULL, &tv);
    }
    libusb_set_interface_alt_setting(h, IF_VS, 0);
out:
    libusb_release_interface(h, IF_VS);
    libusb_release_interface(h, IF_VC);
    libusb_close(h);
    libusb_exit(NULL);
    LOG("released camera (uvcvideo re-attached)\n");
    return rc;
}
