// Window tests create the process-wide System.Windows.Application (one per AppDomain); classes running in parallel
// race on `new App()`. The whole suite takes about a second, so run it sequentially.
[assembly: CollectionBehavior(DisableTestParallelization = true)]
