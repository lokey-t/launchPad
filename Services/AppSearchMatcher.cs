using System.Text;
namespace LaunchPad.Services;

public static class AppSearchMatcher
{
    private sealed record NormalizedName(string Value);
    private static readonly System.Runtime.CompilerServices.ConditionalWeakTable<string, NormalizedName> Names = new();
    public sealed record PreparedQuery(string Needle, (string Raw, string Compact)[] Tokens);
    public static PreparedQuery Prepare(string query) => new(Compact(query), query.Split(' ',StringSplitOptions.RemoveEmptyEntries).Select(t=>(t,Compact(t))).ToArray());
    private static string Compact(string value) => new((value ?? "").Normalize(NormalizationForm.FormKC)
        .Where(char.IsLetterOrDigit).Select(char.ToUpperInvariant).ToArray());
    public static int Score(string name, string path, string query)
        => Score(name, path, Prepare(query));
    public static int Score(string name, string path, PreparedQuery query)
    {
        string text=name == null ? "" : Names.GetValue(name, value=>new(Compact(value))).Value, needle=query.Needle;
        if (needle.Length==0) return int.MaxValue;
        if(text==needle)return 0;
        if(text.StartsWith(needle,StringComparison.Ordinal))return 1;
        if(text.Contains(needle,StringComparison.Ordinal))return 2;
        int score=0;
        foreach(var token in query.Tokens)
        {
            string part=token.Compact;
            if(part.Length==0)continue;
            if(text.Contains(part,StringComparison.Ordinal)){score=Math.Max(score,2);continue;}
            int matched=0;
            foreach(char c in text) if(c==part[matched] && ++matched==part.Length)break;
            if(matched==part.Length){score=Math.Max(score,3);continue;}
            if(part.Length>=4 && text.Length<=128 && OneEdit(text,part)){score=Math.Max(score,4);continue;}
            if((path??"").Contains(token.Raw,StringComparison.OrdinalIgnoreCase)){score=Math.Max(score,5);continue;}
            return int.MaxValue;
        }
        return score;
    }
    private static bool OneEdit(string a,string b)
    {
        if(Math.Abs(a.Length-b.Length)>1)return false;
        int i=0,j=0,errors=0;
        while(i<a.Length&&j<b.Length)
        {
            if(a[i]==b[j]){i++;j++;continue;}
            if(++errors>1)return false;
            if(a.Length>=b.Length)i++;
            if(b.Length>=a.Length)j++;
        }
        return errors+(a.Length-i)+(b.Length-j)<=1;
    }
}
