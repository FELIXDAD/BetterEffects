#import <Foundation/Foundation.h>
#import <Network/Network.h>

// Called only on a worker. If the system cannot answer, ask before fetching.
bool bae_expensive_path(void) {
    nw_path_monitor_t monitor = nw_path_monitor_create();
    dispatch_queue_t queue = dispatch_queue_create("bae.cost", DISPATCH_QUEUE_SERIAL);
    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
    __block bool metered = true;
    nw_path_monitor_set_queue(monitor, queue);
    nw_path_monitor_set_update_handler(monitor, ^(nw_path_t path) {
        metered = nw_path_is_expensive(path) || nw_path_is_constrained(path);
        dispatch_semaphore_signal(ready);
    });
    nw_path_monitor_start(monitor);
    long expired = dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC));
    nw_path_monitor_cancel(monitor);
    __block bool result = true;
    dispatch_sync(queue, ^{ result = metered; });
    return expired || result;
}
