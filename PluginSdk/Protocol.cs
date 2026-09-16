using System.Text.Json;
namespace LaunchPad.PluginSdk;
public sealed class Request
{
    public int ApiVersion { get; set; } = 1;
    public string Id { get; set; }
    public string Method { get; set; }
    public string Query { get; set; }
    public string Command { get; set; }
    public string Value { get; set; }
    public string ContextPath { get; set; }
    public string DataDirectory { get; set; }
    public string WindowTheme { get; set; } = "Light";
    public Dictionary<string,string> Settings { get; set; } = new();
}
public sealed class Result
{
    public string Title { get; set; }
    public string Description { get; set; }
    public string Command { get; set; }
    public string Value { get; set; }
}
public sealed class Response
{
    public int ApiVersion { get; set; } = 1;
    public string Id { get; set; }
    public List<Result> Results { get; set; } = new();
    public string Message { get; set; }
    public string Action { get; set; }
    public string Value { get; set; }
}
public static class Runner
{
    public static async Task Run(Func<Request,Task<Response>> handle)
    {
        using var input = new System.IO.StreamReader(Console.OpenStandardInput(), System.Text.Encoding.UTF8);
        using var output = new System.IO.StreamWriter(Console.OpenStandardOutput(), new System.Text.UTF8Encoding(false)) { AutoFlush = true };
        var line=await input.ReadLineAsync();
        if(line==null || line.Length>262144)return;
        var request=JsonSerializer.Deserialize<Request>(line);
        if(request?.ApiVersion!=1)return;
        var response=await handle(request);
        response.Id=request.Id;
        await output.WriteLineAsync(JsonSerializer.Serialize(response));
    }
}
